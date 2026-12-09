use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::dialog::ParentWindow;
use zmodem2::{Action, Event, FileInfo, Position, Receiver, Sender};

// ===========================================================================
// XMODEM / XMODEM-1K / YMODEM
// ===========================================================================

const SOH: u8 = 0x01;
const STX: u8 = 0x02;
const EOT: u8 = 0x04;
const ACK: u8 = 0x06;
const NAK: u8 = 0x15;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1A;
const CRC_REQ: u8 = b'C';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XyProtocol {
    Xmodem,
    Xmodem1k,
    Ymodem,
}

impl XyProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::Xmodem => "XMODEM",
            Self::Xmodem1k => "XMODEM-1K",
            Self::Ymodem => "YMODEM",
        }
    }
}

pub enum XyOutcome {
    Continue,
    Done(String),
}

fn crc16_xmodem(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            if crc & 0x8000 != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

fn checksum8(data: &[u8]) -> u8 {
    data.iter().fold(0u8, |acc, &b| acc.wrapping_add(b))
}

fn build_packet(blk: u8, payload: &[u8], block_size: usize, use_crc: bool) -> Vec<u8> {
    let header = if block_size == 1024 { STX } else { SOH };
    let mut pkt = Vec::with_capacity(3 + block_size + 2);
    pkt.push(header);
    pkt.push(blk);
    pkt.push(!blk);
    pkt.extend_from_slice(payload);
    if payload.len() < block_size {
        pkt.resize(3 + block_size, SUB);
    }
    if use_crc {
        let crc = crc16_xmodem(&pkt[3..3 + block_size]);
        pkt.push((crc >> 8) as u8);
        pkt.push((crc & 0xFF) as u8);
    } else {
        pkt.push(checksum8(&pkt[3..3 + block_size]));
    }
    pkt
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SendPhase {
    WaitStart,
    WaitBlk0Ack,
    WaitDataStart,
    WaitDataAck,
    WaitEotAck,
    WaitEndBlk0Ack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecvPhase {
    WaitBlk0,
    WaitData,
    WaitEndBlk0,
}

enum XyInner {
    Send {
        proto: XyProtocol,
        name: String,
        file: File,
        total: u64,
        offset: u64,
        blk: u8,
        last_pkt: Vec<u8>,
        use_crc: bool,
        phase: SendPhase,
        retries: u8,
        can_count: u8,
    },
    Recv {
        proto: XyProtocol,
        file: File,
        path: PathBuf,
        buf: Vec<u8>,
        expected_blk: u8,
        use_crc: bool,
        phase: RecvPhase,
        received: u64,
        expected_size: Option<u64>,
        last_handshake: Instant,
        handshake_count: u8,
        can_count: u8,
    },
}

pub struct XyModemSession {
    inner: XyInner,
    last_activity: Instant,
}

impl XyModemSession {
    pub fn new_send(proto: XyProtocol, path: &Path) -> Result<Self, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("无法读取文件: {e}"))?;
        let total = meta.len();
        let file = File::open(path).map_err(|e| format!("无法打开文件: {e}"))?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file.bin")
            .to_string();
        Ok(Self {
            inner: XyInner::Send {
                proto,
                name,
                file,
                total,
                offset: 0,
                blk: 1,
                last_pkt: Vec::new(),
                use_crc: true,
                phase: SendPhase::WaitStart,
                retries: 0,
                can_count: 0,
            },
            last_activity: Instant::now(),
        })
    }

    pub fn new_receive(proto: XyProtocol, save_path: PathBuf) -> Result<Self, String> {
        let file = File::create(&save_path).map_err(|e| format!("无法创建文件: {e}"))?;
        let phase = if proto == XyProtocol::Ymodem {
            RecvPhase::WaitBlk0
        } else {
            RecvPhase::WaitData
        };
        Ok(Self {
            inner: XyInner::Recv {
                proto,
                file,
                path: save_path,
                buf: Vec::new(),
                expected_blk: if phase == RecvPhase::WaitBlk0 { 0 } else { 1 },
                use_crc: true,
                phase,
                received: 0,
                expected_size: None,
                last_handshake: Instant::now() - Duration::from_secs(5),
                handshake_count: 0,
                can_count: 0,
            },
            last_activity: Instant::now(),
        })
    }

    pub fn abort<F>(&mut self, mut send_wire: F)
    where
        F: FnMut(Vec<u8>),
    {
        send_wire(vec![CAN, CAN, CAN, CAN, CAN]);
    }

    pub fn progress_bytes(&self) -> Option<(u64, u64)> {
        match &self.inner {
            XyInner::Send { offset, total, .. } if *total > 0 => {
                Some(((*offset).min(*total) as u64, *total as u64))
            }
            XyInner::Recv {
                received,
                expected_size: Some(total),
                ..
            } if *total > 0 => Some((*received as u64, *total as u64)),
            _ => None,
        }
    }

    pub fn status_text(&self) -> String {
        match &self.inner {
            XyInner::Send {
                proto,
                name,
                offset,
                total,
                phase,
                ..
            } => {
                if *phase == SendPhase::WaitStart {
                    format!("{} 等待接收端就绪: {name}", proto.label())
                } else if let Some(pct) = offset.saturating_mul(100).checked_div(*total) {
                    let sent = (*offset).min(*total);
                    format!(
                        "{} 发送 {name}: {sent}/{total}B ({}%)",
                        proto.label(),
                        pct.min(100)
                    )
                } else {
                    format!("{} 发送 {name}", proto.label())
                }
            }
            XyInner::Recv {
                proto,
                path,
                received,
                expected_size,
                ..
            } => {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file");
                if let Some(total) = expected_size
                    && *total > 0
                {
                    let pct = (received.saturating_mul(100) / *total).min(100);
                    format!("{} 接收 {name}: {received}/{total}B ({pct}%)", proto.label())
                } else {
                    format!("{} 接收 {name}: {received}B", proto.label())
                }
            }
        }
    }

    pub fn pump<F>(&mut self, incoming: &[u8], mut send_wire: F) -> XyOutcome
    where
        F: FnMut(Vec<u8>),
    {
        if !incoming.is_empty() {
            self.last_activity = Instant::now();
        }
        match &mut self.inner {
            XyInner::Send {
                proto,
                name,
                file,
                total,
                offset,
                blk,
                last_pkt,
                use_crc,
                phase,
                retries,
                can_count,
            } => {
                for &b in incoming {
                    if b == CAN {
                        *can_count = can_count.saturating_add(1);
                        if *can_count >= 2 {
                            return XyOutcome::Done(format!("{} 对端取消传输", proto.label()));
                        }
                        continue;
                    }
                    *can_count = 0;
                    match *phase {
                        SendPhase::WaitStart => {
                            if b == CRC_REQ || (b == NAK && *proto != XyProtocol::Ymodem) {
                                *use_crc = b == CRC_REQ;
                                *retries = 0;
                                if *proto == XyProtocol::Ymodem {
                                    let mut blk0 = format!("{name}\0{total}").into_bytes();
                                    let blk0_size = if blk0.len() > 128 { 1024 } else { 128 };
                                    if blk0.len() > blk0_size {
                                        blk0.truncate(blk0_size);
                                    } else {
                                        blk0.resize(blk0_size, 0);
                                    }
                                    *last_pkt = build_packet(0, &blk0, blk0_size, true);
                                    *phase = SendPhase::WaitBlk0Ack;
                                    send_wire(last_pkt.clone());
                                } else if let Err(e) = Self::send_next_data_block(
                                    *proto,
                                    file,
                                    *total,
                                    offset,
                                    blk,
                                    last_pkt,
                                    *use_crc,
                                    phase,
                                    &mut send_wire,
                                ) {
                                    return XyOutcome::Done(format!("读取文件失败: {e}"));
                                }
                            }
                        }
                        SendPhase::WaitBlk0Ack => match b {
                            ACK => {
                                *phase = SendPhase::WaitDataStart;
                                *retries = 0;
                            }
                            NAK => {
                                *retries += 1;
                                if *retries > 10 {
                                    return XyOutcome::Done("YMODEM 块0重试超限".to_string());
                                }
                                send_wire(last_pkt.clone());
                            }
                            _ => {}
                        },
                        SendPhase::WaitDataStart => {
                            if b == CRC_REQ {
                                *retries = 0;
                                if let Err(e) = Self::send_next_data_block(
                                    *proto,
                                    file,
                                    *total,
                                    offset,
                                    blk,
                                    last_pkt,
                                    *use_crc,
                                    phase,
                                    &mut send_wire,
                                ) {
                                    return XyOutcome::Done(format!("读取文件失败: {e}"));
                                }
                            }
                        }
                        SendPhase::WaitDataAck => match b {
                            ACK => {
                                *retries = 0;
                                if let Err(e) = Self::send_next_data_block(
                                    *proto,
                                    file,
                                    *total,
                                    offset,
                                    blk,
                                    last_pkt,
                                    *use_crc,
                                    phase,
                                    &mut send_wire,
                                ) {
                                    return XyOutcome::Done(format!("读取文件失败: {e}"));
                                }
                            }
                            NAK => {
                                *retries += 1;
                                if *retries > 10 {
                                    return XyOutcome::Done(format!("{} 重试超限", proto.label()));
                                }
                                send_wire(last_pkt.clone());
                            }
                            _ => {}
                        },
                        SendPhase::WaitEotAck => match b {
                            ACK => {
                                if *proto == XyProtocol::Ymodem {
                                    let empty = vec![0u8; 128];
                                    *last_pkt = build_packet(0, &empty, 128, true);
                                    *phase = SendPhase::WaitEndBlk0Ack;
                                    send_wire(last_pkt.clone());
                                } else {
                                    return XyOutcome::Done(format!(
                                        "{} 发送完成: {name} ({total}B)",
                                        proto.label(),
                                    ));
                                }
                            }
                            NAK => {
                                *retries += 1;
                                if *retries > 10 {
                                    return XyOutcome::Done(format!("{} EOT 超时", proto.label()));
                                }
                                send_wire(vec![EOT]);
                            }
                            _ => {}
                        },
                        SendPhase::WaitEndBlk0Ack => match b {
                            ACK => {
                                return XyOutcome::Done(format!(
                                    "YMODEM 发送完成: {name} ({total}B)",
                                ));
                            }
                            NAK => {
                                *retries += 1;
                                if *retries > 10 {
                                    return XyOutcome::Done("YMODEM 结束块重试过多".into());
                                }
                                send_wire(last_pkt.clone());
                            }
                            _ => {}
                        },
                    }
                }
                if self.last_activity.elapsed() >= Duration::from_secs(30) {
                    return XyOutcome::Done(format!("{} 发送超时", proto.label()));
                }
                XyOutcome::Continue
            }
            XyInner::Recv {
                proto,
                file,
                path,
                buf,
                expected_blk,
                use_crc,
                phase,
                received,
                expected_size,
                last_handshake,
                handshake_count,
                can_count,
            } => {
                buf.extend_from_slice(incoming);
                if buf.is_empty() && last_handshake.elapsed() >= Duration::from_secs(2) {
                    *last_handshake = Instant::now();
                    *handshake_count = handshake_count.saturating_add(1);
                    if *received > 0 {
                        send_wire(vec![NAK]);
                    } else if *proto != XyProtocol::Ymodem && *handshake_count > 3 {
                        *use_crc = false;
                        send_wire(vec![NAK]);
                    } else {
                        send_wire(vec![if *use_crc { CRC_REQ } else { NAK }]);
                    }
                }

                loop {
                    if buf.is_empty() {
                        break;
                    }
                    match buf[0] {
                        CAN => {
                            buf.remove(0);
                            *can_count = can_count.saturating_add(1);
                            if *can_count >= 2 {
                                return XyOutcome::Done(format!("{} 对端取消传输", proto.label()));
                            }
                        }
                        EOT => {
                            *can_count = 0;
                            buf.remove(0);
                            send_wire(vec![ACK]);
                            if *proto == XyProtocol::Ymodem && *phase == RecvPhase::WaitData {
                                *phase = RecvPhase::WaitEndBlk0;
                                send_wire(vec![CRC_REQ]);
                                continue;
                            }
                            return XyOutcome::Done(format!(
                                "{} 接收完成: {} ({received}B)",
                                proto.label(),
                                path.display()
                            ));
                        }
                        hdr @ (SOH | STX) => {
                            *can_count = 0;
                            let block_size = if hdr == STX { 1024 } else { 128 };
                            let check_len = if *use_crc { 2 } else { 1 };
                            let pkt_len = 3 + block_size + check_len;
                            if buf.len() < pkt_len {
                                break;
                            }
                            let blk = buf[1];
                            let inv = buf[2];
                            let valid_seq = blk.wrapping_add(inv) == 0xFF;
                            let valid_chk = {
                                let payload = &buf[3..3 + block_size];
                                if *use_crc {
                                    let got = u16::from_be_bytes([
                                        buf[3 + block_size],
                                        buf[3 + block_size + 1],
                                    ]);
                                    got == crc16_xmodem(payload)
                                } else {
                                    buf[3 + block_size] == checksum8(payload)
                                }
                            };
                            if !valid_seq {
                                buf.remove(0);
                                continue;
                            }
                            if !valid_chk {
                                buf.drain(..pkt_len);
                                send_wire(vec![NAK]);
                                continue;
                            }
                            let pkt: Vec<u8> = buf.drain(..pkt_len).collect();
                            let payload = &pkt[3..3 + block_size];

                            if *phase == RecvPhase::WaitBlk0 && blk == 0 {
                                if let Some(nul) = payload.iter().position(|&x| x == 0) {
                                    let rest = &payload[nul + 1..];
                                    let size_end = rest
                                        .iter()
                                        .position(|&x| x == 0 || x == b' ')
                                        .unwrap_or(rest.len());
                                    if let Ok(s) = std::str::from_utf8(&rest[..size_end])
                                        && let Ok(sz) = s.parse::<u64>()
                                    {
                                        *expected_size = Some(sz);
                                    }
                                }
                                *phase = RecvPhase::WaitData;
                                *expected_blk = 1;
                                send_wire(vec![ACK, CRC_REQ]);
                                continue;
                            }
                            if *phase == RecvPhase::WaitEndBlk0 && blk == 0 {
                                send_wire(vec![ACK]);
                                return XyOutcome::Done(format!(
                                    "YMODEM 接收完成: {} ({received}B)",
                                    path.display()
                                ));
                            }

                            if blk == *expected_blk {
                                let to_write = if let Some(total) = *expected_size {
                                    let rem = total.saturating_sub(*received) as usize;
                                    &payload[..payload.len().min(rem)]
                                } else {
                                    payload
                                };
                                if !to_write.is_empty() {
                                    if let Err(e) = file.write_all(to_write) {
                                        send_wire(vec![CAN, CAN, CAN]);
                                        return XyOutcome::Done(format!("写入文件失败: {e}"));
                                    }
                                    *received += to_write.len() as u64;
                                }
                                *expected_blk = expected_blk.wrapping_add(1);
                                send_wire(vec![ACK]);
                            } else if blk == expected_blk.wrapping_sub(1) {
                                send_wire(vec![ACK]);
                            } else {
                                send_wire(vec![NAK]);
                            }
                        }
                        _ => {
                            buf.remove(0);
                        }
                    }
                }

                if self.last_activity.elapsed() >= Duration::from_secs(45) {
                    return XyOutcome::Done(format!("{} 接收超时", proto.label()));
                }
                XyOutcome::Continue
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn send_next_data_block<F>(
        proto: XyProtocol,
        file: &mut File,
        total: u64,
        offset: &mut u64,
        blk: &mut u8,
        last_pkt: &mut Vec<u8>,
        use_crc: bool,
        phase: &mut SendPhase,
        send_wire: &mut F,
    ) -> std::io::Result<()>
    where
        F: FnMut(Vec<u8>),
    {
        if *offset >= total {
            *phase = SendPhase::WaitEotAck;
            send_wire(vec![EOT]);
            return Ok(());
        }
        let rem = (total - *offset) as usize;
        let block_size = match proto {
            XyProtocol::Xmodem => 128,
            XyProtocol::Xmodem1k => 1024,
            XyProtocol::Ymodem => {
                if rem <= 128 {
                    128
                } else {
                    1024
                }
            }
        };
        let chunk_len = rem.min(block_size);
        file.seek(SeekFrom::Start(*offset))?;
        let mut payload = vec![0u8; chunk_len];
        file.read_exact(&mut payload)?;
        let pkt = build_packet(*blk, &payload, block_size, use_crc);
        *offset += chunk_len as u64;
        *blk = blk.wrapping_add(1);
        *last_pkt = pkt.clone();
        *phase = SendPhase::WaitDataAck;
        send_wire(pkt);
        Ok(())
    }
}


// ===========================================================================
// ZMODEM
// ===========================================================================

pub enum ZmodemOutcome {
    Continue,
    Done {
        notice: String,
        leftover: Vec<u8>,
    },
}

enum RecvState {
    WaitFile {
        preset_path: Option<PathBuf>,
    },
    WaitSaveDialog {
        rx: mpsc::Receiver<Option<PathBuf>>,
        fallback_name: String,
        size: u64,
    },
    Receiving {
        file: File,
        path: PathBuf,
        name: String,
        received: u64,
        total: u64,
    },
}

enum SendState {
    Sending {
        file: File,
        name: String,
        sent: u64,
        total: u64,
        finished_queued: bool,
    },
}

enum Inner {
    Recv {
        receiver: Receiver,
        state: RecvState,
    },
    Send {
        sender: Sender,
        state: SendState,
    },
}

pub struct ZmodemSession {
    inner: Inner,
    last_activity: Instant,
    pending_wire: Vec<u8>,
}

impl ZmodemSession {
    pub fn new_receive() -> Result<Self, String> {
        Self::new_receive_impl(None)
    }

    pub fn new_receive_to(save_path: PathBuf) -> Result<Self, String> {
        Self::new_receive_impl(Some(save_path))
    }

    fn new_receive_impl(preset_path: Option<PathBuf>) -> Result<Self, String> {
        let mut receiver = Receiver::new().map_err(|e| format!("ZMODEM 初始化失败: {e:?}"))?;
        receiver.set_manual_file_accept(true);
        Ok(Self {
            inner: Inner::Recv {
                receiver,
                state: RecvState::WaitFile { preset_path },
            },
            last_activity: Instant::now(),
            pending_wire: Vec::new(),
        })
    }

    pub fn new_send(path: &Path) -> Result<(Self, String, u64), String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("无法读取文件: {e}"))?;
        let total = meta.len();
        let size_u32 =
            u32::try_from(total).map_err(|_| "ZMODEM 不支持超过 4GB 的文件".to_string())?;
        let file = File::open(path).map_err(|e| format!("无法打开文件: {e}"))?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "无效文件名".to_string())?
            .to_string();

        let mut sender = Sender::new().map_err(|e| format!("ZMODEM 初始化失败: {e:?}"))?;
        sender.set_streaming_window(16);
        let info = FileInfo::new(name.as_bytes(), Some(Position::new(size_u32)));
        sender
            .start_file(info)
            .map_err(|e| format!("ZMODEM 启动发送失败: {e:?}"))?;

        let session = Self {
            inner: Inner::Send {
                sender,
                state: SendState::Sending {
                    file,
                    name: name.clone(),
                    sent: 0,
                    total,
                    finished_queued: false,
                },
            },
            last_activity: Instant::now(),
            pending_wire: Vec::new(),
        };
        Ok((session, name, total))
    }

    pub fn abort<F>(&mut self, mut send_wire: F)
    where
        F: FnMut(Vec<u8>),
    {
        match &mut self.inner {
            Inner::Recv { receiver, .. } => {
                let _ = receiver.abort();
                while let Action::WriteWire(bytes) = receiver.poll() {
                    let len = bytes.len();
                    send_wire(bytes.to_vec());
                    receiver.wire_written(len);
                }
            }
            Inner::Send { sender, .. } => {
                sender.abort();
                while let Action::WriteWire(bytes) = sender.poll() {
                    let len = bytes.len();
                    send_wire(bytes.to_vec());
                    sender.wire_written(len);
                }
            }
        }
    }

    pub fn progress_bytes(&self) -> Option<(u64, u64)> {
        match &self.inner {
            Inner::Recv {
                state: RecvState::Receiving { received, total, .. },
                ..
            } if *total > 0 => Some((*received, *total)),
            Inner::Send {
                state: SendState::Sending { sent, total, .. },
                ..
            } if *total > 0 => Some((*sent, *total)),
            _ => None,
        }
    }

    pub fn status_text(&self) -> String {
        match &self.inner {
            Inner::Recv { state, .. } => match state {
                RecvState::WaitFile { .. } => "ZMODEM 准备接收...".to_string(),
                RecvState::WaitSaveDialog { fallback_name, .. } => {
                    format!("ZMODEM 请选择保存位置: {fallback_name}")
                }
                RecvState::Receiving {
                    name,
                    received,
                    total,
                    ..
                } => {
                    if let Some(pct) = received.saturating_mul(100).checked_div(*total) {
                        format!("ZMODEM 接收 {name}: {received}/{total}B ({}%)", pct.min(100))
                    } else {
                        format!("ZMODEM 接收 {name}: {received}B")
                    }
                }
            },
            Inner::Send { state, .. } => match state {
                SendState::Sending {
                    name, sent, total, ..
                } => {
                    if let Some(pct) = sent.saturating_mul(100).checked_div(*total) {
                        format!("ZMODEM 发送 {name}: {sent}/{total}B ({}%)", pct.min(100))
                    } else {
                        format!("ZMODEM 发送 {name}: {sent}B")
                    }
                }
            },
        }
    }

    pub fn pump<F>(
        &mut self,
        incoming: &[u8],
        mut send_wire: F,
    ) -> ZmodemOutcome
    where
        F: FnMut(Vec<u8>),
    {
        if !incoming.is_empty() {
            self.last_activity = Instant::now();
        }

        // Check async save dialog result if waiting
        if let Inner::Recv { receiver, state } = &mut self.inner
            && let RecvState::WaitSaveDialog {
                rx,
                fallback_name,
                size,
            } = state
        {
            match rx.try_recv() {
                Ok(Some(path)) => match File::create(&path) {
                    Ok(file) => {
                        let name = fallback_name.clone();
                        let total = *size;
                        *state = RecvState::Receiving {
                            file,
                            path,
                            name,
                            received: 0,
                            total,
                        };
                        self.last_activity = Instant::now();
                        if let Err(e) = receiver.accept_file_at(0) {
                            return ZmodemOutcome::Done {
                                notice: format!("ZMODEM 接收启动失败: {e:?}"),
                                leftover: Vec::new(),
                            };
                        }
                    }
                    Err(e) => {
                        let _ = receiver.skip_file();
                        return ZmodemOutcome::Done {
                            notice: format!("无法创建保存文件: {e}"),
                            leftover: Vec::new(),
                        };
                    }
                },
                Ok(None) => {
                    let _ = receiver.skip_file();
                    let _ = receiver.abort();
                    while let Action::WriteWire(bytes) = receiver.poll() {
                        let len = bytes.len();
                        send_wire(bytes.to_vec());
                        receiver.wire_written(len);
                    }
                    return ZmodemOutcome::Done {
                        notice: "ZMODEM 已取消保存".to_string(),
                        leftover: Vec::new(),
                    };
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = receiver.skip_file();
                    return ZmodemOutcome::Done {
                        notice: "ZMODEM 保存对话框异常关闭".to_string(),
                        leftover: Vec::new(),
                    };
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if !incoming.is_empty() && self.pending_wire.len() < 1024 * 1024 {
                        self.pending_wire.extend_from_slice(incoming);
                    }
                    return ZmodemOutcome::Continue;
                }
            }
        }

        let buffered: Vec<u8>;
        let data: &[u8] = if self.pending_wire.is_empty() {
            incoming
        } else {
            self.pending_wire.extend_from_slice(incoming);
            buffered = std::mem::take(&mut self.pending_wire);
            &buffered
        };

        let mut offset = 0usize;
        loop {
            let result = match &mut self.inner {
                Inner::Recv { receiver, state } => {
                    let prev_offset = offset;
                    if offset < data.len() {
                        match receiver.submit_wire(&data[offset..]) {
                            Ok(n) => offset += n,
                            Err(e) => {
                                return ZmodemOutcome::Done {
                                    notice: format!("ZMODEM 接收错误: {e:?}"),
                                    leftover: Vec::new(),
                                };
                            }
                        }
                    }

                    loop {
                        match receiver.poll() {
                            Action::WriteWire(bytes) => {
                                let len = bytes.len();
                                send_wire(bytes.to_vec());
                                receiver.wire_written(len);
                            }
                            Action::WriteFile(bytes) => {
                                let len = bytes.len();
                                if let RecvState::Receiving {
                                    file, received, ..
                                } = state
                                {
                                    if let Err(e) = file.write_all(bytes) {
                                        let _ = receiver.abort();
                                        while let Action::WriteWire(b) = receiver.poll() {
                                            let blen = b.len();
                                            send_wire(b.to_vec());
                                            receiver.wire_written(blen);
                                        }
                                        return ZmodemOutcome::Done {
                                            notice: format!("写入文件失败: {e}"),
                                            leftover: Vec::new(),
                                        };
                                    }
                                    *received += len as u64;
                                }
                                if let Err(e) = receiver.file_written(len) {
                                    return ZmodemOutcome::Done {
                                        notice: format!("ZMODEM 接收确认失败: {e:?}"),
                                        leftover: Vec::new(),
                                    };
                                }
                            }
                            Action::Event(ev) => match ev {
                                Event::FileStarted(info) => {
                                    let raw = String::from_utf8_lossy(info.name).to_string();
                                    let clean_name = Path::new(&raw)
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or("received.bin")
                                        .to_string();
                                    let size = info.size.map_or(0, |p| u64::from(p.get()));
                                    if let RecvState::WaitFile { preset_path } = state
                                        && let Some(path) = preset_path.take()
                                    {
                                        match File::create(&path) {
                                            Ok(file) => {
                                                *state = RecvState::Receiving {
                                                    file,
                                                    path,
                                                    name: clean_name,
                                                    received: 0,
                                                    total: size,
                                                };
                                                if let Err(e) = receiver.accept_file_at(0) {
                                                    return ZmodemOutcome::Done {
                                                        notice: format!("ZMODEM 接收启动失败: {e:?}"),
                                                        leftover: Vec::new(),
                                                    };
                                                }
                                            }
                                            Err(e) => {
                                                let _ = receiver.skip_file();
                                                return ZmodemOutcome::Done {
                                                    notice: format!("无法创建保存文件: {e}"),
                                                    leftover: Vec::new(),
                                                };
                                            }
                                        }
                                        continue;
                                    }
                                    let cwd = std::env::current_dir()
                                        .unwrap_or_else(|_| PathBuf::from("."));
                                    let (tx, rx) = mpsc::channel();
                                    let dlg_name = clean_name.clone();
                                    let parent = ParentWindow::capture();
                                    thread::spawn(move || {
                                        let chosen = parent.with_dialog(|d| {
                                            d.set_file_name(&dlg_name)
                                                .set_directory(&cwd)
                                                .save_file()
                                        });
                                        let _ = tx.send(chosen);
                                    });
                                    *state = RecvState::WaitSaveDialog {
                                        rx,
                                        fallback_name: clean_name,
                                        size,
                                    };
                                    if offset < data.len() {
                                        self.pending_wire.extend_from_slice(&data[offset..]);
                                    }
                                    return ZmodemOutcome::Continue;
                                }
                                Event::FileCompleted => {}
                                Event::SessionCompleted => {
                                    let notice = if let RecvState::Receiving {
                                        path, received, ..
                                    } = state
                                    {
                                        format!(
                                            "ZMODEM 接收完成: {} ({received}B)",
                                            path.display()
                                        )
                                    } else {
                                        "ZMODEM 接收完成".to_string()
                                    };
                                    return ZmodemOutcome::Done {
                                        notice,
                                        leftover: data[offset..].to_vec(),
                                    };
                                }
                                Event::Aborted => {
                                    return ZmodemOutcome::Done {
                                        notice: "ZMODEM 接收已中止".to_string(),
                                        leftover: data[offset..].to_vec(),
                                    };
                                }
                                _ => {}
                            },
                            Action::Idle => break,
                            _ => break,
                        }
                    }

                    if offset < data.len() {
                        if offset > prev_offset {
                            continue;
                        }
                        if self.pending_wire.len() < 1024 * 1024 {
                            self.pending_wire.extend_from_slice(&data[offset..]);
                        }
                        return ZmodemOutcome::Continue;
                    }
                    if self.last_activity.elapsed() >= Duration::from_secs(10) {
                        self.last_activity = Instant::now();
                        if receiver.timeout().is_err() {
                            return ZmodemOutcome::Done {
                                notice: "ZMODEM 接收超时".to_string(),
                                leftover: Vec::new(),
                            };
                        }
                        continue;
                    }
                    ZmodemOutcome::Continue
                }
                Inner::Send { sender, state } => {
                    let prev_offset = offset;
                    if offset < data.len() {
                        match sender.submit_wire(&data[offset..]) {
                            Ok(n) => offset += n,
                            Err(e) => {
                                return ZmodemOutcome::Done {
                                    notice: format!("ZMODEM 发送错误: {e:?}"),
                                    leftover: Vec::new(),
                                };
                            }
                        }
                    }

                    loop {
                        match sender.poll() {
                            Action::WriteWire(bytes) => {
                                let len = bytes.len();
                                send_wire(bytes.to_vec());
                                sender.wire_written(len);
                            }
                            Action::ReadFile { offset: pos, max_len } => {
                                let SendState::Sending { file, sent, .. } = state;
                                if let Err(e) = file.seek(SeekFrom::Start(u64::from(pos.get()))) {
                                    sender.abort();
                                    while let Action::WriteWire(b) = sender.poll() {
                                        let blen = b.len();
                                        send_wire(b.to_vec());
                                        sender.wire_written(blen);
                                    }
                                    return ZmodemOutcome::Done {
                                        notice: format!("读取文件失败: {e}"),
                                        leftover: Vec::new(),
                                    };
                                }
                                let mut buf = vec![0u8; max_len];
                                match file.read(&mut buf) {
                                    Ok(n) => {
                                        *sent = u64::from(pos.get()) + n as u64;
                                        if let Err(e) = sender.submit_file(&buf[..n]) {
                                            return ZmodemOutcome::Done {
                                                notice: format!("ZMODEM 提交数据失败: {e:?}"),
                                                leftover: Vec::new(),
                                            };
                                        }
                                    }
                                    Err(e) => {
                                        sender.abort();
                                        while let Action::WriteWire(b) = sender.poll() {
                                            let blen = b.len();
                                            send_wire(b.to_vec());
                                            sender.wire_written(blen);
                                        }
                                        return ZmodemOutcome::Done {
                                            notice: format!("读取文件失败: {e}"),
                                            leftover: Vec::new(),
                                        };
                                    }
                                }
                            }
                            Action::Event(ev) => match ev {
                                Event::FileCompleted => {
                                    let SendState::Sending {
                                        finished_queued, ..
                                    } = state;
                                    if !*finished_queued {
                                        *finished_queued = true;
                                        let _ = sender.finish();
                                    }
                                }
                                Event::SessionCompleted => {
                                    let SendState::Sending { name, total, .. } = state;
                                    return ZmodemOutcome::Done {
                                        notice: format!("ZMODEM 发送完成: {name} ({total}B)"),
                                        leftover: data[offset..].to_vec(),
                                    };
                                }
                                Event::Aborted => {
                                    return ZmodemOutcome::Done {
                                        notice: "ZMODEM 发送已中止".to_string(),
                                        leftover: data[offset..].to_vec(),
                                    };
                                }
                                _ => {}
                            },
                            Action::Idle => break,
                            _ => break,
                        }
                    }

                    if offset < data.len() {
                        if offset > prev_offset {
                            continue;
                        }
                        if self.pending_wire.len() < 1024 * 1024 {
                            self.pending_wire.extend_from_slice(&data[offset..]);
                        }
                        return ZmodemOutcome::Continue;
                    }
                    if self.last_activity.elapsed() >= Duration::from_secs(10) {
                        self.last_activity = Instant::now();
                        if sender.timeout().is_err() {
                            return ZmodemOutcome::Done {
                                notice: "ZMODEM 发送超时".to_string(),
                                leftover: Vec::new(),
                            };
                        }
                        continue;
                    }
                    ZmodemOutcome::Continue
                }
            };
            return result;
        }
    }
}

/// Detect ZMODEM `ZRQINIT` header (`ZPAD ZDLE ZHEX '0' '0'` or `ZPAD ZDLE ZBIN 0x00`) in raw rx stream.
pub fn find_zmodem_init(data: &[u8]) -> Option<usize> {
    if data.len() < 5 {
        return None;
    }
    (0..=data.len() - 5).find(|&i| {
        data[i] == b'*'
            && data[i + 1] == 0x18
            && ((data[i + 2] == b'B' && data[i + 3] == b'0' && data[i + 4] == b'0')
                || ((data[i + 2] == b'A' || data[i + 2] == b'C') && data[i + 3] == 0x00))
    })
}

/// Parse a dropped/pasted path and return it if it points to an existing local regular file.
pub fn parse_dropped_file(text: &str) -> Option<PathBuf> {
    let mut s = text.trim();
    if s.is_empty() || s.contains('\n') || s.contains('\r') {
        return None;
    }
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s = &s[1..s.len() - 1];
    }
    if s.is_empty() {
        return None;
    }
    let p = Path::new(s);
    if p.is_file() {
        Some(p.to_path_buf())
    } else {
        None
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ymodem_loopback_transfer() {
        let dir = std::env::temp_dir();
        let src_path = dir.join("xy_test_src.bin");
        let dst_path = dir.join("xy_test_dst.bin");
        let payload: Vec<u8> = (0..300u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&src_path, &payload).unwrap();

        let mut sender = XyModemSession::new_send(XyProtocol::Ymodem, &src_path).unwrap();
        let mut receiver = XyModemSession::new_receive(XyProtocol::Ymodem, dst_path.clone()).unwrap();

        let mut s_to_r = Vec::new();
        let mut r_to_s = Vec::new();
        let mut send_done = false;
        let mut recv_done = false;

        for _ in 0..32 {
            let rx_in = std::mem::take(&mut s_to_r);
            if !recv_done
                && let XyOutcome::Done(_) = receiver.pump(&rx_in, |b| r_to_s.extend_from_slice(&b))
            {
                recv_done = true;
            }
            let tx_in = std::mem::take(&mut r_to_s);
            if !send_done
                && let XyOutcome::Done(_) = sender.pump(&tx_in, |b| s_to_r.extend_from_slice(&b))
            {
                send_done = true;
            }
            if send_done && recv_done {
                break;
            }
        }

        assert!(send_done);
        assert!(recv_done);
        let got = std::fs::read(&dst_path).unwrap();
        assert_eq!(got, payload);
        let _ = std::fs::remove_file(&src_path);
        let _ = std::fs::remove_file(&dst_path);
    }

    #[test]
    fn test_find_zmodem_init() {
        assert_eq!(find_zmodem_init(b"rz\r**\x18B00000000000000"), Some(4));
        assert_eq!(find_zmodem_init(b"hello world"), None);
        assert_eq!(find_zmodem_init(b"*\x18B0"), None);
    }

    #[test]
    fn test_parse_dropped_file_rejects_nonexistent() {
        assert!(parse_dropped_file("hello\nworld").is_none());
        assert!(parse_dropped_file("\"C:\\definitely_not_a_file_12345.bin\"").is_none());
    }
}
