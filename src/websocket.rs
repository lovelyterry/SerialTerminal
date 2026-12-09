use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tungstenite::Message;

use crate::network::{NetConfig, NetEvent};

pub fn build_ws_url(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        trimmed.to_string()
    } else {
        format!("ws://{trimmed}:{port}")
    }
}

fn parse_ws_host_port(url: &str, fallback_port: u16) -> Option<(String, u16)> {
    let is_tls = url.starts_with("wss://");
    let rest = url
        .strip_prefix("wss://")
        .or_else(|| url.strip_prefix("ws://"))?;
    let authority_raw = rest.split('/').next()?.split('?').next()?;
    let authority = authority_raw
        .rsplit_once('@')
        .map_or(authority_raw, |(_, h)| h);
    let default_port = if is_tls { 443 } else { fallback_port };
    if let Some(bracket_end) = authority.strip_prefix('[').and_then(|s| s.find(']')) {
        let host = &authority[1..=bracket_end];
        let port = authority[bracket_end + 2..]
            .strip_prefix(':')
            .and_then(|p| p.parse().ok())
            .unwrap_or(default_port);
        Some((host.to_string(), port))
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p.parse().unwrap_or(default_port);
        Some((h.to_string(), port))
    } else {
        Some((authority.to_string(), default_port))
    }
}

pub fn open_websocket(
    cfg: &NetConfig,
    event_tx: Sender<NetEvent>,
    cmd_rx: Receiver<Vec<u8>>,
    stop_flag: Arc<AtomicBool>,
) -> Result<Vec<JoinHandle<()>>, String> {
    let url = build_ws_url(&cfg.host, cfg.port);
    let timeout = Duration::from_secs(cfg.connect_timeout_secs.max(1));
    let (mut ws, _resp) = if let Some((h, p)) = parse_ws_host_port(&url, cfg.port) {
        let sock = (h.as_str(), p)
            .to_socket_addrs()
            .map_err(|e| format!("解析 WebSocket 地址 {h}:{p} 失败: {e}"))?
            .next()
            .ok_or_else(|| format!("无法解析 WebSocket 地址 {h}:{p}"))?;
        let tcp = TcpStream::connect_timeout(&sock, timeout)
            .map_err(|e| format!("WebSocket 连接 {url} 失败: {e}"))?;
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(2)));
        tungstenite::client_tls_with_config(&url, tcp, None, None)
            .map_err(|e| format!("WebSocket 握手 {url} 失败: {e}"))?
    } else {
        tungstenite::connect(&url).map_err(|e| format!("WebSocket 连接 {url} 失败: {e}"))?
    };

    match ws.get_mut() {
        tungstenite::stream::MaybeTlsStream::Plain(s) => {
            let _ = s.set_nodelay(true);
            let _ = s.set_read_timeout(Some(Duration::from_millis(25)));
            let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
        }
        tungstenite::stream::MaybeTlsStream::NativeTls(s) => {
            let _ = s.get_mut().set_nodelay(true);
            let _ = s
                .get_mut()
                .set_read_timeout(Some(Duration::from_millis(25)));
            let _ = s
                .get_mut()
                .set_write_timeout(Some(Duration::from_secs(2)));
        }
        _ => {}
    }

    let handle = thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            while let Ok(bytes) = cmd_rx.try_recv() {
                let msg = match String::from_utf8(bytes) {
                    Ok(text) => Message::Text(text.into()),
                    Err(e) => Message::Binary(e.into_bytes().into()),
                };
                if let Err(e) = ws.send(msg) {
                    let _ = event_tx.send(NetEvent::Disconnected(format!(
                        "WebSocket 发送失败: {e}"
                    )));
                    return;
                }
            }

            match ws.read() {
                Ok(Message::Text(text)) => {
                    if !text.is_empty() {
                        let _ = event_tx.send(NetEvent::Data(text.as_bytes().to_vec()));
                    }
                }
                Ok(Message::Binary(bin)) => {
                    if !bin.is_empty() {
                        let _ = event_tx.send(NetEvent::Data(bin.to_vec()));
                    }
                }
                Ok(Message::Close(_)) => {
                    let _ = event_tx.send(NetEvent::Disconnected(
                        "WebSocket 对端已关闭连接".to_string(),
                    ));
                    break;
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(ref e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    let _ = event_tx.send(NetEvent::Disconnected(
                        "WebSocket 连接已关闭".to_string(),
                    ));
                    break;
                }
                Err(e) => {
                    if !stop_flag.load(Ordering::Relaxed) {
                        let _ = event_tx.send(NetEvent::Disconnected(format!(
                            "WebSocket 读取错误: {e}"
                        )));
                    }
                    break;
                }
            }
        }
        let _ = ws.close(None);
    });

    Ok(vec![handle])
}
