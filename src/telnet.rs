use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::network::{NetConfig, NetEvent};

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;

const OPT_BINARY: u8 = 0;
const OPT_ECHO: u8 = 1;
const OPT_SGA: u8 = 3;
const OPT_TTYPE: u8 = 24;
const OPT_NAWS: u8 = 31;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TelnetState {
    Data,
    Iac,
    Negotiate(u8),
    Subnegotiate,
    SubnegotiateIac,
}

/// Stateful parser that strips Telnet IAC negotiations from incoming bytes
/// and produces appropriate RFC 854 responses.
pub struct TelnetParser {
    state: TelnetState,
    sub_buf: Vec<u8>,
    cols: u16,
    rows: u16,
    sent_will: [bool; 256],
    sent_do: [bool; 256],
}

impl TelnetParser {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            state: TelnetState::Data,
            sub_buf: Vec::new(),
            cols: cols.max(1),
            rows: rows.max(1),
            sent_will: [false; 256],
            sent_do: [false; 256],
        }
    }

    pub fn feed(&mut self, input: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let mut data_out = Vec::with_capacity(input.len());
        let mut reply_out = Vec::new();

        for &b in input {
            match self.state {
                TelnetState::Data => {
                    if b == IAC {
                        self.state = TelnetState::Iac;
                    } else {
                        data_out.push(b);
                    }
                }
                TelnetState::Iac => match b {
                    IAC => {
                        data_out.push(IAC);
                        self.state = TelnetState::Data;
                    }
                    WILL | WONT | DO | DONT => {
                        self.state = TelnetState::Negotiate(b);
                    }
                    SB => {
                        self.sub_buf.clear();
                        self.state = TelnetState::Subnegotiate;
                    }
                    _ => {
                        self.state = TelnetState::Data;
                    }
                },
                TelnetState::Negotiate(cmd) => {
                    self.handle_negotiate(cmd, b, &mut reply_out);
                    self.state = TelnetState::Data;
                }
                TelnetState::Subnegotiate => {
                    if b == IAC {
                        self.state = TelnetState::SubnegotiateIac;
                    } else if self.sub_buf.len() < 256 {
                        self.sub_buf.push(b);
                    }
                }
                TelnetState::SubnegotiateIac => {
                    if b == SE {
                        self.handle_subnegotiate(&mut reply_out);
                        self.sub_buf.clear();
                        self.state = TelnetState::Data;
                    } else if b == IAC {
                        if self.sub_buf.len() < 256 {
                            self.sub_buf.push(IAC);
                        }
                        self.state = TelnetState::Subnegotiate;
                    } else {
                        self.sub_buf.clear();
                        self.state = TelnetState::Data;
                    }
                }
            }
        }

        (data_out, reply_out)
    }

    fn handle_negotiate(&mut self, cmd: u8, opt: u8, reply: &mut Vec<u8>) {
        match cmd {
            DO => match opt {
                OPT_BINARY | OPT_SGA | OPT_TTYPE => {
                    if !self.sent_will[opt as usize] {
                        self.sent_will[opt as usize] = true;
                        reply.extend_from_slice(&[IAC, WILL, opt]);
                    }
                }
                OPT_NAWS => {
                    if !self.sent_will[opt as usize] {
                        self.sent_will[opt as usize] = true;
                        reply.extend_from_slice(&[IAC, WILL, OPT_NAWS]);
                        let [ch, cl] = self.cols.to_be_bytes();
                        let [rh, rl] = self.rows.to_be_bytes();
                        reply.extend_from_slice(&[IAC, SB, OPT_NAWS, ch, cl, rh, rl, IAC, SE]);
                    }
                }
                _ => {
                    reply.extend_from_slice(&[IAC, WONT, opt]);
                }
            },
            WILL => match opt {
                OPT_BINARY | OPT_ECHO | OPT_SGA => {
                    if !self.sent_do[opt as usize] {
                        self.sent_do[opt as usize] = true;
                        reply.extend_from_slice(&[IAC, DO, opt]);
                    }
                }
                _ => {
                    reply.extend_from_slice(&[IAC, DONT, opt]);
                }
            },
            DONT => {
                self.sent_will[opt as usize] = false;
            }
            WONT => {
                self.sent_do[opt as usize] = false;
            }
            _ => {}
        }
    }

    fn handle_subnegotiate(&self, reply: &mut Vec<u8>) {
        // IAC SB TTYPE SEND (1) IAC SE -> IAC SB TTYPE IS (0) "xterm-256color" IAC SE
        if self.sub_buf.as_slice() == [OPT_TTYPE, 1] {
            reply.extend_from_slice(&[IAC, SB, OPT_TTYPE, 0]);
            reply.extend_from_slice(b"xterm-256color");
            reply.extend_from_slice(&[IAC, SE]);
        }
    }
}

pub fn escape_telnet_tx(input: &[u8]) -> Vec<u8> {
    if !input.contains(&IAC) {
        return input.to_vec();
    }
    let mut out = Vec::with_capacity(input.len() + 8);
    for &b in input {
        out.push(b);
        if b == IAC {
            out.push(IAC);
        }
    }
    out
}

pub fn open_telnet(
    cfg: &NetConfig,
    event_tx: Sender<NetEvent>,
    cmd_rx: Receiver<Vec<u8>>,
    stop_flag: Arc<AtomicBool>,
) -> Result<Vec<JoinHandle<()>>, String> {
    let addr = cfg.address();
    let sock_addr = addr
        .to_socket_addrs()
        .map_err(|e| format!("解析地址 {addr} 失败: {e}"))?
        .next()
        .ok_or_else(|| format!("无法解析地址 {addr}"))?;
    let timeout = Duration::from_secs(cfg.connect_timeout_secs.max(1));
    let stream = TcpStream::connect_timeout(&sock_addr, timeout)
        .map_err(|e| format!("Telnet 连接 {addr} 失败: {e}"))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let mut reader = stream
        .try_clone()
        .map_err(|e| format!("克隆 Telnet Socket 失败: {e}"))?;
    let writer = Arc::new(Mutex::new(stream));

    let cols = cfg.term_cols;
    let rows = cfg.term_rows;
    let stop_r = Arc::clone(&stop_flag);
    let tx_r = event_tx.clone();
    let reply_writer = Arc::clone(&writer);
    let h_read = thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut parser = TelnetParser::new(cols, rows);
        while !stop_r.load(Ordering::Relaxed) {
            match reader.read(&mut buf) {
                Ok(0) => {
                    if !stop_r.swap(true, Ordering::Relaxed) {
                        let _ = tx_r.send(NetEvent::Disconnected("Telnet 对端已关闭连接".to_string()));
                    }
                    break;
                }
                Ok(n) => {
                    let (data, reply) = parser.feed(&buf[..n]);
                    if !reply.is_empty()
                        && let Ok(mut w) = reply_writer.lock()
                        && w.write_all(&reply).is_err()
                    {
                        if !stop_r.swap(true, Ordering::Relaxed) {
                            let _ = tx_r.send(NetEvent::Disconnected("Telnet 协商写入失败".to_string()));
                        }
                        break;
                    }
                    if !data.is_empty() {
                        let _ = tx_r.send(NetEvent::Data(data));
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => {
                    if !stop_r.swap(true, Ordering::Relaxed) {
                        let _ = tx_r.send(NetEvent::Disconnected(format!("Telnet 读取错误: {e}")));
                    }
                    break;
                }
            }
        }
    });

    let stop_w = stop_flag;
    let tx_w = event_tx;
    let h_write = thread::spawn(move || {
        while !stop_w.load(Ordering::Relaxed) {
            match cmd_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(data) => {
                    let escaped = escape_telnet_tx(&data);
                    let write_res = writer.lock().map(|mut w| w.write_all(&escaped));
                    if let Ok(Err(e)) = write_res {
                        if !stop_w.swap(true, Ordering::Relaxed) {
                            let _ = tx_w.send(NetEvent::Disconnected(format!("Telnet 发送失败: {e}")));
                        }
                        break;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if let Ok(w) = writer.lock() {
            let _ = w.shutdown(Shutdown::Both);
        }
    });

    Ok(vec![h_read, h_write])
}

#[cfg(test)]
mod tests {
    use super::{
        DO, IAC, OPT_ECHO, OPT_NAWS, OPT_TTYPE, SB, SE, TelnetParser, WILL, WONT,
        escape_telnet_tx,
    };

    #[test]
    fn test_telnet_parser_strips_negotiation_and_replies() {
        let mut p = TelnetParser::new(100, 30);
        let input = [
            IAC, DO, OPT_NAWS,
            IAC, DO, OPT_TTYPE,
            IAC, WILL, OPT_ECHO,
            b'l', b'o', b'g', b'i', b'n', b':', b' ',
            IAC, IAC, b'!',
        ];
        let (data, reply) = p.feed(&input);
        assert_eq!(data, b"login: \xff!");
        assert!(reply.starts_with(&[IAC, WILL, OPT_NAWS, IAC, SB, OPT_NAWS]));
        assert!(reply.windows(3).any(|w| w == [IAC, WILL, OPT_TTYPE]));
        assert!(reply.windows(3).any(|w| w == [IAC, DO, OPT_ECHO]));
    }

    #[test]
    fn test_telnet_parser_ttype_subnegotiation_and_tx_escape() {
        let mut p = TelnetParser::new(80, 24);
        let input = [IAC, SB, OPT_TTYPE, 1, IAC, SE, IAC, DO, 99];
        let (data, reply) = p.feed(&input);
        assert!(data.is_empty());
        assert!(reply.windows(14).any(|w| w == b"xterm-256color"));
        assert!(reply.ends_with(&[IAC, WONT, 99]));

        assert_eq!(escape_telnet_tx(b"a\xffb"), b"a\xff\xffb");
    }
}
