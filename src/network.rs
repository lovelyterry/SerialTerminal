#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetProtocol {
    TcpClient,
    TcpServer,
    UdpClient,
    UdpServer,
    Ssh,
    Telnet,
    WebSocket,
}

impl NetProtocol {
    pub const ALL: &'static [Self] = &[
        Self::Ssh,
        Self::Telnet,
        Self::WebSocket,
        Self::TcpClient,
        Self::TcpServer,
        Self::UdpClient,
        Self::UdpServer,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "tcp" | "tcp-c" | "tcp-client" => Some(Self::TcpClient),
            "tcp-s" | "tcps" | "tcp-server" => Some(Self::TcpServer),
            "udp" | "udp-c" | "udp-client" => Some(Self::UdpClient),
            "udp-s" | "udps" | "udp-server" => Some(Self::UdpServer),
            "ssh" => Some(Self::Ssh),
            "telnet" => Some(Self::Telnet),
            "ws" | "wss" | "websocket" => Some(Self::WebSocket),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TcpClient => "TCP Client (客户端)",
            Self::TcpServer => "TCP Server (服务端)",
            Self::UdpClient => "UDP Client (客户端)",
            Self::UdpServer => "UDP Server (服务端)",
            Self::Ssh => "SSH",
            Self::Telnet => "Telnet",
            Self::WebSocket => "WS/WSS",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::TcpClient => "TCP",
            Self::TcpServer => "TCP-S",
            Self::UdpClient => "UDP",
            Self::UdpServer => "UDP-S",
            Self::Ssh => "SSH",
            Self::Telnet => "TELNET",
            Self::WebSocket => "WS",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Self::Ssh => 22,
            Self::Telnet => 23,
            Self::WebSocket => 80,
            Self::TcpClient | Self::TcpServer | Self::UdpClient | Self::UdpServer => 8080,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NetConfig {
    pub protocol: NetProtocol,
    pub host: String,
    pub port: u16,
    pub local_port: u16,
    pub connect_timeout_secs: u64,
    pub auto_reconnect: bool,
    pub udp_broadcast: bool,
    pub multicast_addr: String,
    pub idle_timeout_secs: u64,
    pub ssh_user: String,
    pub ssh_password: String,
    pub ssh_key_path: String,
    pub term_cols: u16,
    pub term_rows: u16,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            protocol: NetProtocol::TcpClient,
            host: "127.0.0.1".to_string(),
            port: 8080,
            local_port: 0,
            connect_timeout_secs: 3,
            auto_reconnect: false,
            udp_broadcast: false,
            multicast_addr: String::new(),
            idle_timeout_secs: 0,
            ssh_user: "root".to_string(),
            ssh_password: String::new(),
            ssh_key_path: String::new(),
            term_cols: 80,
            term_rows: 24,
        }
    }
}

impl NetConfig {
    pub fn address(&self) -> String {
        if self.protocol == NetProtocol::WebSocket {
            return crate::websocket::build_ws_url(&self.host, self.port);
        }
        format!("{}:{}", self.host.trim(), self.port)
    }

    pub fn summary(&self) -> String {
        if self.protocol == NetProtocol::Ssh {
            let user = if self.ssh_user.trim().is_empty() {
                "root"
            } else {
                self.ssh_user.trim()
            };
            return format!("{} {}@{}", self.protocol.short_label(), user, self.address());
        }
        format!("{} {}", self.protocol.short_label(), self.address())
    }
}

#[derive(Debug)]
pub enum NetEvent {
    Data(Vec<u8>),
    Notice(String),
    Error(String),
    ClientCount(usize),
    Disconnected(String),
}

pub struct NetworkConnection {
    pub event_rx: Receiver<NetEvent>,
    cmd_tx: Sender<Vec<u8>>,
    stop_flag: Arc<AtomicBool>,
    client_count: Arc<AtomicUsize>,
    handles: Vec<JoinHandle<()>>,
}

impl NetworkConnection {
    pub fn open(cfg: &NetConfig) -> Result<Self, String> {
        let addr = cfg.address();
        let (event_tx, event_rx) = mpsc::channel::<NetEvent>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<Vec<u8>>();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let client_count = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();

        match cfg.protocol {
            NetProtocol::Ssh => {
                client_count.store(1, Ordering::Relaxed);
                handles = crate::ssh::open_ssh(
                    cfg,
                    event_tx,
                    cmd_rx,
                    Arc::clone(&stop_flag),
                )?;
            }
            NetProtocol::Telnet => {
                client_count.store(1, Ordering::Relaxed);
                handles = crate::telnet::open_telnet(
                    cfg,
                    event_tx,
                    cmd_rx,
                    Arc::clone(&stop_flag),
                )?;
            }
            NetProtocol::WebSocket => {
                client_count.store(1, Ordering::Relaxed);
                handles = crate::websocket::open_websocket(
                    cfg,
                    event_tx,
                    cmd_rx,
                    Arc::clone(&stop_flag),
                )?;
            }
            NetProtocol::TcpClient => {
                let sock_addr = addr
                    .to_socket_addrs()
                    .map_err(|e| format!("解析地址 {addr} 失败: {e}"))?
                    .next()
                    .ok_or_else(|| format!("无法解析地址 {addr}"))?;
                let timeout = Duration::from_secs(cfg.connect_timeout_secs.max(1));
                let stream = TcpStream::connect_timeout(&sock_addr, timeout)
                    .map_err(|e| format!("TCP 连接 {addr} 失败: {e}"))?;
                let _ = stream.set_read_timeout(Some(Duration::from_millis(40)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let mut reader = stream
                    .try_clone()
                    .map_err(|e| format!("TCP 克隆句柄失败: {e}"))?;
                let mut writer = stream;
                client_count.store(1, Ordering::Relaxed);

                let r_stop = Arc::clone(&stop_flag);
                let r_tx = event_tx.clone();
                handles.push(thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while !r_stop.load(Ordering::Relaxed) {
                        match reader.read(&mut buf) {
                            Ok(0) => {
                                if !r_stop.load(Ordering::Relaxed) {
                                    let _ = r_tx.send(NetEvent::Disconnected(
                                        "远端已关闭 TCP 连接".into(),
                                    ));
                                }
                                break;
                            }
                            Ok(n) => {
                                if r_tx.send(NetEvent::Data(buf[..n].to_vec())).is_err() {
                                    break;
                                }
                            }
                            Err(ref e)
                                if e.kind() == ErrorKind::TimedOut
                                    || e.kind() == ErrorKind::WouldBlock => {}
                            Err(e) => {
                                if !r_stop.load(Ordering::Relaxed) {
                                    let _ = r_tx.send(NetEvent::Disconnected(format!(
                                        "TCP 连接断开: {e}"
                                    )));
                                }
                                break;
                            }
                        }
                    }
                }));

                let w_stop = Arc::clone(&stop_flag);
                let w_tx = event_tx;
                handles.push(thread::spawn(move || {
                    while !w_stop.load(Ordering::Relaxed) {
                        match cmd_rx.recv_timeout(Duration::from_millis(30)) {
                            Ok(data) => {
                                if let Err(e) = writer.write_all(&data).and_then(|_| writer.flush())
                                {
                                    let _ = writer.shutdown(Shutdown::Both);
                                    if !w_stop.load(Ordering::Relaxed) {
                                        let _ = w_tx.send(NetEvent::Error(format!("TCP 发送失败: {e}")));
                                        let _ = w_tx.send(NetEvent::Disconnected("TCP 连接已断开".into()));
                                    }
                                    break;
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }));
            }

            NetProtocol::TcpServer => {
                let listener = TcpListener::bind(&addr)
                    .map_err(|e| format!("TCP 监听 {addr} 失败: {e}"))?;
                listener
                    .set_nonblocking(true)
                    .map_err(|e| format!("TCP 设置非阻塞失败: {e}"))?;

                let clients: Arc<Mutex<Vec<(u64, TcpStream, Instant)>>> =
                    Arc::new(Mutex::new(Vec::new()));
                let idle_limit = cfg.idle_timeout_secs;

                let a_stop = Arc::clone(&stop_flag);
                let a_clients = Arc::clone(&clients);
                let a_cnt = Arc::clone(&client_count);
                let a_tx = event_tx.clone();
                handles.push(thread::spawn(move || {
                    let mut last_sweep = Instant::now();
                    let mut next_client_id: u64 = 1;
                    let mut client_handles: Vec<thread::JoinHandle<()>> = Vec::new();
                    while !a_stop.load(Ordering::Relaxed) {
                        client_handles.retain(|h| !h.is_finished());
                        if idle_limit > 0 && last_sweep.elapsed() >= Duration::from_secs(1) {
                            last_sweep = Instant::now();
                            if let Ok(mut list) = a_clients.lock() {
                                let before = list.len();
                                list.retain(|(_, s, last_seen)| {
                                    if last_seen.elapsed() >= Duration::from_secs(idle_limit) {
                                        let _ = s.shutdown(Shutdown::Both);
                                        false
                                    } else {
                                        true
                                    }
                                });
                                if list.len() != before {
                                    a_cnt.store(list.len(), Ordering::Relaxed);
                                    let _ = a_tx.send(NetEvent::ClientCount(list.len()));
                                    let _ = a_tx.send(NetEvent::Notice(format!(
                                        "已清理 {} 个超时客户端",
                                        before - list.len()
                                    )));
                                }
                            }
                        }
                        match listener.accept() {
                            Ok((stream, peer)) => {
                                let _ = stream.set_nonblocking(false);
                                let _ = stream.set_read_timeout(Some(Duration::from_millis(40)));
                                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                                if let Ok(writer_clone) = stream.try_clone() {
                                    let client_id = next_client_id;
                                    next_client_id = next_client_id.wrapping_add(1);
                                    let count = if let Ok(mut list) = a_clients.lock() {
                                        list.push((client_id, writer_clone, Instant::now()));
                                        list.len()
                                    } else {
                                        0
                                    };
                                    a_cnt.store(count, Ordering::Relaxed);
                                    let _ = a_tx.send(NetEvent::ClientCount(count));
                                    let _ = a_tx.send(NetEvent::Notice(format!(
                                        "TCP 客户端接入: {peer} (当前 {count})"
                                    )));

                                    let c_stop = Arc::clone(&a_stop);
                                    let c_tx = a_tx.clone();
                                    let c_clients = Arc::clone(&a_clients);
                                    let c_cnt = Arc::clone(&a_cnt);
                                    let mut reader = stream;
                                    client_handles.push(thread::spawn(move || {
                                        let mut buf = [0u8; 4096];
                                        let mut disconnected = false;
                                        while !c_stop.load(Ordering::Relaxed) {
                                            match reader.read(&mut buf) {
                                                Ok(0) => {
                                                    disconnected = true;
                                                    break;
                                                }
                                                Ok(n) => {
                                                    if let Ok(mut list) = c_clients.lock()
                                                        && let Some((_, _, last_seen)) = list
                                                            .iter_mut()
                                                            .find(|(id, _, _)| *id == client_id)
                                                    {
                                                        *last_seen = Instant::now();
                                                    }
                                                    if c_tx
                                                        .send(NetEvent::Data(buf[..n].to_vec()))
                                                        .is_err()
                                                    {
                                                        break;
                                                    }
                                                }
                                                Err(ref e)
                                                    if e.kind() == ErrorKind::TimedOut
                                                        || e.kind() == ErrorKind::WouldBlock => {}
                                                Err(_) => {
                                                    disconnected = true;
                                                    break;
                                                }
                                            }
                                        }
                                        if disconnected {
                                            let rem = if let Ok(mut list) = c_clients.lock() {
                                                let before = list.len();
                                                list.retain(|(id, _, _)| *id != client_id);
                                                if list.len() != before {
                                                    Some(list.len())
                                                } else {
                                                    None
                                                }
                                            } else {
                                                None
                                            };
                                            if let Some(len) = rem {
                                                c_cnt.store(len, Ordering::Relaxed);
                                                let _ = c_tx.send(NetEvent::ClientCount(len));
                                                let _ = c_tx.send(NetEvent::Notice(format!(
                                                    "TCP 客户端断开: {peer}"
                                                )));
                                            }
                                        }
                                    }));
                                }
                            }
                            Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                                thread::sleep(Duration::from_millis(30));
                            }
                            Err(e) => {
                                if !a_stop.load(Ordering::Relaxed) {
                                    let _ = a_tx.send(NetEvent::Error(format!("Accept 错误: {e}")));
                                }
                                thread::sleep(Duration::from_millis(100));
                            }
                        }
                    }
                    if let Ok(mut list) = a_clients.lock() {
                        for (_, s, _) in list.drain(..) {
                            let _ = s.shutdown(Shutdown::Both);
                        }
                    }
                    for h in client_handles {
                        let _ = h.join();
                    }
                }));

                let w_stop = Arc::clone(&stop_flag);
                let w_clients = clients;
                let w_cnt = Arc::clone(&client_count);
                let w_tx = event_tx;
                handles.push(thread::spawn(move || {
                    while !w_stop.load(Ordering::Relaxed) {
                        match cmd_rx.recv_timeout(Duration::from_millis(30)) {
                            Ok(data) => {
                                let snapshot: Vec<(u64, TcpStream)> = if let Ok(list) = w_clients.lock() {
                                    if list.is_empty() {
                                        let _ = w_tx.send(NetEvent::Notice(
                                            "当前无 TCP 客户端连接，数据未发送".into(),
                                        ));
                                        Vec::new()
                                    } else {
                                        list.iter()
                                            .filter_map(|(id, s, _)| s.try_clone().ok().map(|c| (*id, c)))
                                            .collect()
                                    }
                                } else {
                                    Vec::new()
                                };
                                if !snapshot.is_empty() {
                                    let mut ok_ids = Vec::new();
                                    let mut failed_ids = Vec::new();
                                    for (id, mut s) in snapshot {
                                        if s.write_all(&data).and_then(|_| s.flush()).is_ok() {
                                            ok_ids.push(id);
                                        } else {
                                            let _ = s.shutdown(Shutdown::Both);
                                            failed_ids.push(id);
                                        }
                                    }
                                    if let Ok(mut list) = w_clients.lock() {
                                        let before = list.len();
                                        let now = Instant::now();
                                        list.retain_mut(|(id, s, last_seen)| {
                                            if failed_ids.contains(id) {
                                                let _ = s.shutdown(Shutdown::Both);
                                                false
                                            } else {
                                                if ok_ids.contains(id) {
                                                    *last_seen = now;
                                                }
                                                true
                                            }
                                        });
                                        if list.len() != before {
                                            w_cnt.store(list.len(), Ordering::Relaxed);
                                            let _ = w_tx.send(NetEvent::ClientCount(list.len()));
                                        }
                                    }
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }));
            }

            NetProtocol::UdpClient => {
                let bind_addr = format!("0.0.0.0:{}", cfg.local_port);
                let sock = UdpSocket::bind(&bind_addr)
                    .map_err(|e| format!("UDP 绑定 {bind_addr} 失败: {e}"))?;
                if cfg.udp_broadcast {
                    let _ = sock.set_broadcast(true);
                }
                let mcast = cfg.multicast_addr.trim();
                if !mcast.is_empty() {
                    let mcast_ip: Ipv4Addr = mcast
                        .parse()
                        .map_err(|_| format!("无效组播 IP: {mcast}"))?;
                    sock.join_multicast_v4(&mcast_ip, &Ipv4Addr::UNSPECIFIED)
                        .map_err(|e| format!("加入 UDP 组播 {mcast} 失败: {e}"))?;
                }
                sock.connect(&addr)
                    .map_err(|e| format!("UDP 目标 {addr} 无效: {e}"))?;
                let _ = sock.set_read_timeout(Some(Duration::from_millis(40)));
                let reader = sock
                    .try_clone()
                    .map_err(|e| format!("UDP 克隆失败: {e}"))?;
                client_count.store(1, Ordering::Relaxed);

                let r_stop = Arc::clone(&stop_flag);
                let r_tx = event_tx.clone();
                handles.push(thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while !r_stop.load(Ordering::Relaxed) {
                        match reader.recv(&mut buf) {
                            Ok(n) if n > 0 => {
                                if r_tx.send(NetEvent::Data(buf[..n].to_vec())).is_err() {
                                    break;
                                }
                            }
                            Ok(_) => {}
                            Err(ref e)
                                if e.kind() == ErrorKind::TimedOut
                                    || e.kind() == ErrorKind::WouldBlock => {}
                            Err(e) => {
                                if !r_stop.load(Ordering::Relaxed) {
                                    let _ = r_tx.send(NetEvent::Error(format!("UDP 接收错误: {e}")));
                                    thread::sleep(Duration::from_millis(50));
                                }
                            }
                        }
                    }
                }));

                let w_stop = Arc::clone(&stop_flag);
                let w_tx = event_tx;
                handles.push(thread::spawn(move || {
                    while !w_stop.load(Ordering::Relaxed) {
                        match cmd_rx.recv_timeout(Duration::from_millis(30)) {
                            Ok(data) => {
                                if let Err(e) = sock.send(&data)
                                    && !w_stop.load(Ordering::Relaxed)
                                {
                                    let _ = w_tx.send(NetEvent::Error(format!("UDP 发送失败: {e}")));
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }));
            }

            NetProtocol::UdpServer => {
                let sock = UdpSocket::bind(&addr)
                    .map_err(|e| format!("UDP 监听 {addr} 失败: {e}"))?;
                let mcast = cfg.multicast_addr.trim();
                if !mcast.is_empty() {
                    let mcast_ip: Ipv4Addr = mcast
                        .parse()
                        .map_err(|_| format!("无效组播 IP: {mcast}"))?;
                    sock.join_multicast_v4(&mcast_ip, &Ipv4Addr::UNSPECIFIED)
                        .map_err(|e| format!("加入 UDP 组播 {mcast} 失败: {e}"))?;
                }
                let _ = sock.set_read_timeout(Some(Duration::from_millis(40)));
                let reader = sock
                    .try_clone()
                    .map_err(|e| format!("UDP 克隆失败: {e}"))?;

                const MAX_UDP_PEERS: usize = 256;
                let peers: Arc<Mutex<HashMap<String, (SocketAddr, Instant)>>> =
                    Arc::new(Mutex::new(HashMap::new()));

                let r_stop = Arc::clone(&stop_flag);
                let r_peers = Arc::clone(&peers);
                let r_cnt = Arc::clone(&client_count);
                let r_tx = event_tx.clone();
                handles.push(thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while !r_stop.load(Ordering::Relaxed) {
                        match reader.recv_from(&mut buf) {
                            Ok((n, peer)) if n > 0 => {
                                if let Ok(mut map) = r_peers.lock() {
                                    let key = peer.to_string();
                                    let is_new = !map.contains_key(&key);
                                    if is_new && map.len() >= MAX_UDP_PEERS {
                                        if let Some(oldest_key) = map
                                            .iter()
                                            .min_by_key(|(_, (_, ts))| *ts)
                                            .map(|(k, _)| k.clone())
                                        {
                                            map.remove(&oldest_key);
                                        }
                                    }
                                    map.insert(key, (peer, Instant::now()));
                                    if is_new {
                                        r_cnt.store(map.len(), Ordering::Relaxed);
                                        let _ = r_tx.send(NetEvent::ClientCount(map.len()));
                                        let _ = r_tx.send(NetEvent::Notice(format!(
                                            "UDP 远端接入: {peer}"
                                        )));
                                    }
                                }
                                if r_tx.send(NetEvent::Data(buf[..n].to_vec())).is_err() {
                                    break;
                                }
                            }
                            Ok(_) => {}
                            Err(ref e)
                                if e.kind() == ErrorKind::TimedOut
                                    || e.kind() == ErrorKind::WouldBlock => {}
                            Err(e) => {
                                if !r_stop.load(Ordering::Relaxed) {
                                    let _ = r_tx.send(NetEvent::Error(format!("UDP 接收错误: {e}")));
                                    thread::sleep(Duration::from_millis(50));
                                }
                            }
                        }
                    }
                }));

                let w_stop = Arc::clone(&stop_flag);
                let w_peers = peers;
                let w_tx = event_tx;
                handles.push(thread::spawn(move || {
                    while !w_stop.load(Ordering::Relaxed) {
                        match cmd_rx.recv_timeout(Duration::from_millis(30)) {
                            Ok(data) => {
                                let addrs: Vec<SocketAddr> = w_peers
                                    .lock()
                                    .map(|m| m.values().map(|(a, _)| *a).collect())
                                    .unwrap_or_default();
                                if addrs.is_empty() {
                                    let _ = w_tx.send(NetEvent::Notice(
                                        "尚无 UDP 远端发来数据包，无法回传".into(),
                                    ));
                                } else {
                                    for p in addrs {
                                        if let Err(e) = sock.send_to(&data, p) {
                                            let _ = w_tx.send(NetEvent::Error(format!(
                                                "UDP 发送至 {p} 失败: {e}"
                                            )));
                                        }
                                    }
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }));
            }
        }

        Ok(Self {
            event_rx,
            cmd_tx,
            stop_flag,
            client_count,
            handles,
        })
    }

    pub fn send(&self, data: Vec<u8>) -> Result<(), String> {
        self.cmd_tx
            .send(data)
            .map_err(|_| "网络发送通道已关闭".to_string())
    }

    pub fn client_count(&self) -> usize {
        self.client_count.load(Ordering::Relaxed)
    }
}

impl Drop for NetworkConnection {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tcp_server_and_client_loopback() {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        let srv = NetworkConnection::open(&NetConfig {
            protocol: NetProtocol::TcpServer,
            host: "127.0.0.1".into(),
            port,
            ..NetConfig::default()
        })
        .unwrap();

        let cli = NetworkConnection::open(&NetConfig {
            protocol: NetProtocol::TcpClient,
            host: "127.0.0.1".into(),
            port,
            ..NetConfig::default()
        })
        .unwrap();

        thread::sleep(Duration::from_millis(80));
        cli.send(b"ping-net".to_vec()).unwrap();

        let mut got = false;
        for _ in 0..20 {
            if let Ok(NetEvent::Data(d)) = srv.event_rx.recv_timeout(Duration::from_millis(50)) {
                assert_eq!(d, b"ping-net");
                got = true;
                break;
            }
        }
        assert!(got);

        srv.send(b"pong-net".to_vec()).unwrap();
        let mut got_pong = false;
        for _ in 0..20 {
            if let Ok(NetEvent::Data(d)) = cli.event_rx.recv_timeout(Duration::from_millis(50)) {
                assert_eq!(d, b"pong-net");
                got_pong = true;
                break;
            }
        }
        assert!(got_pong);
    }
}
