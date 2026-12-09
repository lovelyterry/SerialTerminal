#![allow(dead_code)]

use std::io::{ErrorKind, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serialport::SerialPortType;

use crate::config::SerialConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortEntry {
    pub port_name: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PinState {
    pub cts: bool,
    pub dsr: bool,
    pub cd: bool,
    pub ri: bool,
}

/// Enumerate available serial ports sorted naturally by COM number.
pub fn list_ports() -> Vec<PortEntry> {
    let mut entries: Vec<PortEntry> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|info| {
            let clean_desc = match info.port_type {
                SerialPortType::UsbPort(usb) => usb
                    .product
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| usb.manufacturer.filter(|s| !s.trim().is_empty()))
                    .map(|s| {
                        s.replace(&format!("({})", info.port_name), "")
                            .trim()
                            .to_string()
                    })
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(&info.port_name))
                    .unwrap_or_else(|| "USB Serial".to_string()),
                SerialPortType::BluetoothPort => "Bluetooth".to_string(),
                SerialPortType::PciPort => "PCI".to_string(),
                SerialPortType::Unknown => String::new(),
            };
            let display_name = if clean_desc.is_empty() {
                info.port_name.clone()
            } else {
                format!("{} - {clean_desc}", info.port_name)
            };
            PortEntry {
                port_name: info.port_name,
                display_name,
            }
        })
        .collect();

    entries.sort_by(|a, b| {
        let num_a = com_sort_key(&a.port_name);
        let num_b = com_sort_key(&b.port_name);
        num_a.cmp(&num_b).then_with(|| a.port_name.cmp(&b.port_name))
    });

    entries
}

fn write_all_retry(port: &mut dyn Write, mut data: &[u8], stop: &AtomicBool) -> std::io::Result<()> {
    let mut last_progress = Instant::now();
    while !data.is_empty() {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        match port.write(data) {
            Ok(0) => {
                if last_progress.elapsed() >= Duration::from_secs(5) {
                    return Err(std::io::Error::new(
                        ErrorKind::TimedOut,
                        "串口写入超时",
                    ));
                }
                thread::sleep(Duration::from_millis(5));
            }
            Ok(n) => {
                data = &data[n..];
                last_progress = Instant::now();
            }
            Err(ref e)
                if matches!(
                    e.kind(),
                    ErrorKind::Interrupted | ErrorKind::TimedOut | ErrorKind::WouldBlock
                ) =>
            {
                if last_progress.elapsed() >= Duration::from_secs(5) {
                    return Err(std::io::Error::new(
                        ErrorKind::TimedOut,
                        "串口写入超时",
                    ));
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn com_sort_key(port_name: &str) -> (u8, u32) {
    let upper = port_name.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix("COM")
        && let Ok(n) = rest.parse::<u32>()
    {
        return (0, n);
    }
    (1, u32::MAX)
}

#[derive(Debug)]
pub enum SerialEvent {
    Data(Vec<u8>),
    Pins(PinState),
    Error(String),
    Notice(String),
    Disconnected(String),
}

enum WriterCmd {
    Bytes(Vec<u8>),
    SetDtr(bool),
    SetRts(bool),
    PulseDtr,
    SendBreak,
}

pub struct SerialConnection {
    pub event_rx: Receiver<SerialEvent>,
    cmd_tx: Sender<WriterCmd>,
    stop_flag: Arc<AtomicBool>,
    reader_handle: Option<JoinHandle<()>>,
    writer_handle: Option<JoinHandle<()>>,
}

impl SerialConnection {
    pub fn open(cfg: &SerialConfig) -> Result<Self, String> {
        let port_name = cfg.port_name.trim();
        if port_name.is_empty() {
            return Err("未指定串口名称".to_string());
        }

        let mut reader_port = serialport::new(port_name, cfg.baud_rate)
            .data_bits(cfg.data_bits.to_serialport())
            .stop_bits(cfg.stop_bits.to_serialport())
            .parity(cfg.parity.to_serialport())
            .flow_control(cfg.flow_control.to_serialport())
            .timeout(Duration::from_millis(20))
            .open()
            .map_err(|e| format!("无法打开 {port_name}: {e}"))?;

        let mut writer_port = reader_port
            .try_clone()
            .map_err(|e| format!("无法初始化 {port_name}: {e}"))?;

        let (event_tx, event_rx) = mpsc::channel::<SerialEvent>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<WriterCmd>();
        let stop_flag = Arc::new(AtomicBool::new(false));

        let read_stop = Arc::clone(&stop_flag);
        let read_event_tx = event_tx.clone();
        let reader_handle = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while !read_stop.load(Ordering::Relaxed) {
                match reader_port.read(&mut buf) {
                    Ok(0) => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Ok(n) => {
                        if read_event_tx
                            .send(SerialEvent::Data(buf[..n].to_vec()))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(ref e)
                        if e.kind() == ErrorKind::TimedOut
                            || e.kind() == ErrorKind::Interrupted
                            || e.kind() == ErrorKind::WouldBlock =>
                    {
                        continue;
                    }
                    Err(e) => {
                        if !read_stop.load(Ordering::Relaxed) {
                            let _ = read_event_tx
                                .send(SerialEvent::Disconnected(format!("串口已断开: {e}")));
                        }
                        break;
                    }
                }
            }
        });

        let write_stop = Arc::clone(&stop_flag);
        let write_event_tx = event_tx;
        let writer_handle = thread::spawn(move || {
            let mut last_pins: Option<PinState> = None;
            let mut last_pin_poll = Instant::now() - Duration::from_secs(1);

            while !write_stop.load(Ordering::Relaxed) {
                match cmd_rx.recv_timeout(Duration::from_millis(30)) {
                    Ok(WriterCmd::Bytes(data)) => {
                        if let Err(e) = write_all_retry(&mut *writer_port, &data, &write_stop)
                            .and_then(|()| writer_port.flush())
                            && !write_stop.load(Ordering::Relaxed)
                        {
                            let _ = write_event_tx
                                .send(SerialEvent::Error(format!("写入失败: {e}")));
                        }
                    }
                    Ok(WriterCmd::SetDtr(level)) => {
                        if let Err(e) = writer_port.write_data_terminal_ready(level) {
                            let _ = write_event_tx
                                .send(SerialEvent::Error(format!("DTR 设置失败: {e}")));
                        }
                    }
                    Ok(WriterCmd::SetRts(level)) => {
                        if let Err(e) = writer_port.write_request_to_send(level) {
                            let _ = write_event_tx
                                .send(SerialEvent::Error(format!("RTS 设置失败: {e}")));
                        }
                    }
                    Ok(WriterCmd::PulseDtr) => {
                        let res = writer_port.write_data_terminal_ready(false).and_then(|_| {
                            thread::sleep(Duration::from_millis(120));
                            writer_port.write_data_terminal_ready(true)
                        });
                        match res {
                            Ok(()) => {
                                let _ = write_event_tx
                                    .send(SerialEvent::Notice("DTR pulse sent (120ms)".into()));
                            }
                            Err(e) => {
                                let _ = write_event_tx
                                    .send(SerialEvent::Error(format!("DTR 控制失败: {e}")));
                            }
                        }
                    }
                    Ok(WriterCmd::SendBreak) => {
                        let res = writer_port.set_break().and_then(|_| {
                            thread::sleep(Duration::from_millis(250));
                            writer_port.clear_break()
                        });
                        match res {
                            Ok(()) => {
                                let _ = write_event_tx
                                    .send(SerialEvent::Notice("Break signal sent (250ms)".into()));
                            }
                            Err(e) => {
                                let _ = write_event_tx
                                    .send(SerialEvent::Error(format!("发送 Break 失败: {e}")));
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }

                if last_pin_poll.elapsed() >= Duration::from_millis(250) {
                    last_pin_poll = Instant::now();
                    let pins = PinState {
                        cts: writer_port.read_clear_to_send().unwrap_or(false),
                        dsr: writer_port.read_data_set_ready().unwrap_or(false),
                        cd: writer_port.read_carrier_detect().unwrap_or(false),
                        ri: writer_port.read_ring_indicator().unwrap_or(false),
                    };
                    if last_pins != Some(pins) {
                        last_pins = Some(pins);
                        let _ = write_event_tx.send(SerialEvent::Pins(pins));
                    }
                }
            }
        });

        Ok(Self {
            event_rx,
            cmd_tx,
            stop_flag,
            reader_handle: Some(reader_handle),
            writer_handle: Some(writer_handle),
        })
    }

    pub fn send(&self, data: Vec<u8>) -> Result<(), String> {
        self.cmd_tx
            .send(WriterCmd::Bytes(data))
            .map_err(|_| "串口发送通道已关闭".to_string())
    }

    pub fn set_dtr(&self, level: bool) -> Result<(), String> {
        self.cmd_tx
            .send(WriterCmd::SetDtr(level))
            .map_err(|_| "串口控制通道已关闭".to_string())
    }

    pub fn set_rts(&self, level: bool) -> Result<(), String> {
        self.cmd_tx
            .send(WriterCmd::SetRts(level))
            .map_err(|_| "串口控制通道已关闭".to_string())
    }

    pub fn pulse_dtr(&self) -> Result<(), String> {
        self.cmd_tx
            .send(WriterCmd::PulseDtr)
            .map_err(|_| "串口控制通道已关闭".to_string())
    }

    pub fn send_break(&self) -> Result<(), String> {
        self.cmd_tx
            .send(WriterCmd::SendBreak)
            .map_err(|_| "串口控制通道已关闭".to_string())
    }
}

impl Drop for SerialConnection {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.reader_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.writer_handle.take() {
            let _ = h.join();
        }
    }
}
