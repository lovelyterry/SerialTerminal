#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardMode {
    TcpClient,
    UdpClient,
    TcpServer,
    UdpServer,
    ComPort,
}

impl ForwardMode {
    pub const ALL: &'static [Self] = &[
        Self::TcpClient,
        Self::UdpClient,
        Self::TcpServer,
        Self::UdpServer,
        Self::ComPort,
    ];

    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_lowercase().as_str() {
            "tcp" | "tcp-c" | "tcpc" | "1" => Some(Self::TcpClient),
            "udp" | "udp-c" | "udpc" | "2" => Some(Self::UdpClient),
            "tcp-s" | "tcps" | "tcp-server" | "3" => Some(Self::TcpServer),
            "udp-s" | "udps" | "udp-server" | "4" => Some(Self::UdpServer),
            "com" | "serial" | "5" => Some(Self::ComPort),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TcpClient => "tcp",
            Self::UdpClient => "udp",
            Self::TcpServer => "tcp-s",
            Self::UdpServer => "udp-s",
            Self::ComPort => "com",
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|&m| m == self).unwrap_or(0) as isize;
        let len = Self::ALL.len() as isize;
        Self::ALL[((idx + delta).rem_euclid(len)) as usize]
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ForwardSnapshot {
    pub id: usize,
    pub mode: ForwardMode,
    pub address: String,
    pub enabled: bool,
    pub connected: bool,
    pub read_bytes: u64,
    pub written_bytes: u64,
    pub conns: usize,
    pub last_error: String,
}

#[derive(Debug)]
pub enum ForwardEvent {
    Inbound { target_id: usize, data: Vec<u8> },
    Notice(String),
}

struct TargetStats {
    read_bytes: AtomicU64,
    written_bytes: AtomicU64,
    connected: AtomicBool,
    conns: AtomicU64,
    last_error: Mutex<String>,
}

impl TargetStats {
    fn new() -> Self {
        Self {
            read_bytes: AtomicU64::new(0),
            written_bytes: AtomicU64::new(0),
            connected: AtomicBool::new(false),
            conns: AtomicU64::new(0),
            last_error: Mutex::new(String::new()),
        }
    }

    fn set_error(&self, err: String) {
        if let Ok(mut guard) = self.last_error.lock() {
            *guard = err;
        }
    }

    fn get_error(&self) -> String {
        self.last_error
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

struct RunningWorker {
    stop: Arc<AtomicBool>,
    out_tx: SyncSender<Vec<u8>>,
    handles: Vec<JoinHandle<()>>,
}

impl RunningWorker {
    fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        drop(self.out_tx);
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

struct ForwardTarget {
    id: usize,
    mode: ForwardMode,
    address: String,
    enabled: bool,
    stats: Arc<TargetStats>,
    worker: Option<RunningWorker>,
}

pub struct ForwardManager {
    next_id: usize,
    targets: HashMap<usize, ForwardTarget>,
    event_tx: Sender<ForwardEvent>,
    pub event_rx: Receiver<ForwardEvent>,
}

impl ForwardManager {
    pub fn new() -> Self {
        let (event_tx, event_rx) = mpsc::channel();
        Self {
            next_id: 1,
            targets: HashMap::new(),
            event_tx,
            event_rx,
        }
    }

    pub fn add(&mut self, mode: ForwardMode, address: String) -> Result<usize, String> {
        let address = address.trim().to_string();
        if address.is_empty() {
            return Err("转发地址不能为空".to_string());
        }
        let id = self.next_id;
        let stats = Arc::new(TargetStats::new());
        let worker = spawn_worker(id, mode, &address, Arc::clone(&stats), self.event_tx.clone())?;

        self.next_id += 1;
        self.targets.insert(
            id,
            ForwardTarget {
                id,
                mode,
                address: address.clone(),
                enabled: true,
                stats,
                worker: Some(worker),
            },
        );
        let _ = self.event_tx.send(ForwardEvent::Notice(format!(
            "[forward] #{id} {} {address} connected",
            mode.as_str()
        )));
        Ok(id)
    }

    pub fn remove(&mut self, id: usize) -> Result<(), String> {
        let Some(mut target) = self.targets.remove(&id) else {
            return Err(format!("forward #{id} not found"));
        };
        if let Some(worker) = target.worker.take() {
            worker.stop();
        }
        let _ = self
            .event_tx
            .send(ForwardEvent::Notice(format!("[forward] #{id} removed")));
        Ok(())
    }

    pub fn disable(&mut self, id: usize) -> Result<(), String> {
        let Some(target) = self.targets.get_mut(&id) else {
            return Err(format!("forward #{id} not found"));
        };
        target.enabled = false;
        if let Some(worker) = target.worker.take() {
            worker.stop();
        }
        target.stats.connected.store(false, Ordering::Relaxed);
        target.stats.conns.store(0, Ordering::Relaxed);
        let _ = self
            .event_tx
            .send(ForwardEvent::Notice(format!("[forward] #{id} disabled")));
        Ok(())
    }

    pub fn enable(&mut self, id: usize) -> Result<(), String> {
        let Some(target) = self.targets.get_mut(&id) else {
            return Err(format!("forward #{id} not found"));
        };
        if target.enabled && target.stats.connected.load(Ordering::Relaxed) {
            return Ok(());
        }
        if let Some(worker) = target.worker.take() {
            worker.stop();
        }
        let worker = spawn_worker(
            id,
            target.mode,
            &target.address,
            Arc::clone(&target.stats),
            self.event_tx.clone(),
        )?;
        target.worker = Some(worker);
        target.enabled = true;
        target.stats.set_error(String::new());
        let _ = self
            .event_tx
            .send(ForwardEvent::Notice(format!("[forward] #{id} enabled")));
        Ok(())
    }

    pub fn update(&mut self, id: usize, mode: ForwardMode, address: String) -> Result<(), String> {
        let address = address.trim().to_string();
        if address.is_empty() {
            return Err("转发地址不能为空".to_string());
        }
        let was_enabled = {
            let Some(target) = self.targets.get_mut(&id) else {
                return Err(format!("forward #{id} not found"));
            };
            if let Some(worker) = target.worker.take() {
                worker.stop();
            }
            target.mode = mode;
            target.address = address;
            target.stats.connected.store(false, Ordering::Relaxed);
            let prev_enabled = target.enabled;
            target.enabled = false;
            prev_enabled
        };

        if was_enabled {
            self.enable(id)?;
        } else {
            let _ = self.event_tx.send(ForwardEvent::Notice(format!(
                "[forward] #{id} updated (disabled)"
            )));
        }
        Ok(())
    }

    pub fn broadcast(&self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        for target in self.targets.values() {
            if !target.enabled {
                continue;
            }
            if let Some(worker) = &target.worker {
                let _ = worker.out_tx.try_send(data.to_vec());
            }
        }
    }

    pub fn list(&self) -> Vec<ForwardSnapshot> {
        let mut items: Vec<ForwardSnapshot> = self
            .targets
            .values()
            .map(|t| ForwardSnapshot {
                id: t.id,
                mode: t.mode,
                address: t.address.clone(),
                enabled: t.enabled,
                connected: t.stats.connected.load(Ordering::Relaxed),
                read_bytes: t.stats.read_bytes.load(Ordering::Relaxed),
                written_bytes: t.stats.written_bytes.load(Ordering::Relaxed),
                conns: t.stats.conns.load(Ordering::Relaxed) as usize,
                last_error: t.stats.get_error(),
            })
            .collect();
        items.sort_by_key(|i| i.id);
        items
    }

    pub fn active_count(&self) -> usize {
        self.targets
            .values()
            .filter(|t| t.enabled && t.stats.connected.load(Ordering::Relaxed))
            .count()
    }
}

impl Drop for ForwardManager {
    fn drop(&mut self) {
        for (_, mut target) in self.targets.drain() {
            if let Some(worker) = target.worker.take() {
                worker.stop();
            }
        }
    }
}

fn spawn_worker(
    id: usize,
    mode: ForwardMode,
    address: &str,
    stats: Arc<TargetStats>,
    event_tx: Sender<ForwardEvent>,
) -> Result<RunningWorker, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (out_tx, out_rx) = mpsc::sync_channel::<Vec<u8>>(256);

    match mode {
        ForwardMode::TcpClient => {
            let sock_addr = address
                .to_socket_addrs()
                .map_err(|e| format!("解析转发地址 {address} 失败: {e}"))?
                .next()
                .ok_or_else(|| format!("无法解析转发地址 {address}"))?;
            let stream = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(3))
                .map_err(|e| format!("TCP 连接 {address} 失败: {e}"))?;
            let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let mut reader = stream
                .try_clone()
                .map_err(|e| format!("TCP 克隆句柄失败: {e}"))?;
            let mut writer = stream;
            stats.connected.store(true, Ordering::Relaxed);

            let r_stop = Arc::clone(&stop);
            let r_stats = Arc::clone(&stats);
            let r_tx = event_tx.clone();
            let h_read = thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while !r_stop.load(Ordering::Relaxed) {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            r_stats.connected.store(false, Ordering::Relaxed);
                            r_stats.set_error("EOF".into());
                            let _ = r_tx.send(ForwardEvent::Notice(format!(
                                "[forward] #{id} disconnected"
                            )));
                            break;
                        }
                        Ok(n) => {
                            r_stats.read_bytes.fetch_add(n as u64, Ordering::Relaxed);
                            let _ = r_tx.send(ForwardEvent::Inbound {
                                target_id: id,
                                data: buf[..n].to_vec(),
                            });
                        }
                        Err(ref e)
                            if e.kind() == ErrorKind::TimedOut
                                || e.kind() == ErrorKind::WouldBlock => {}
                        Err(e) => {
                            if !r_stop.load(Ordering::Relaxed) {
                                r_stats.connected.store(false, Ordering::Relaxed);
                                r_stats.set_error(e.to_string());
                                let _ = r_tx.send(ForwardEvent::Notice(format!(
                                    "[forward] #{id} error: {e}"
                                )));
                            }
                            break;
                        }
                    }
                }
            });

            let w_stop = Arc::clone(&stop);
            let w_stats = Arc::clone(&stats);
            let h_write = thread::spawn(move || {
                while !w_stop.load(Ordering::Relaxed) {
                    match out_rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(data) => match writer.write_all(&data) {
                            Ok(()) => {
                                w_stats
                                    .written_bytes
                                    .fetch_add(data.len() as u64, Ordering::Relaxed);
                            }
                            Err(e) => {
                                let _ = writer.shutdown(Shutdown::Both);
                                w_stats.set_error(e.to_string());
                                w_stats.connected.store(false, Ordering::Relaxed);
                                break;
                            }
                        },
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            });

            Ok(RunningWorker {
                stop,
                out_tx,
                handles: vec![h_read, h_write],
            })
        }

        ForwardMode::UdpClient => {
            let sock = UdpSocket::bind("0.0.0.0:0")
                .map_err(|e| format!("UDP 绑定失败: {e}"))?;
            sock.connect(address)
                .map_err(|e| format!("UDP 连接 {address} 失败: {e}"))?;
            let _ = sock.set_read_timeout(Some(Duration::from_millis(50)));
            let reader = sock
                .try_clone()
                .map_err(|e| format!("UDP 克隆失败: {e}"))?;
            stats.connected.store(true, Ordering::Relaxed);

            let r_stop = Arc::clone(&stop);
            let r_stats = Arc::clone(&stats);
            let r_tx = event_tx;
            let h_read = thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while !r_stop.load(Ordering::Relaxed) {
                    match reader.recv(&mut buf) {
                        Ok(n) if n > 0 => {
                            r_stats.read_bytes.fetch_add(n as u64, Ordering::Relaxed);
                            let _ = r_tx.send(ForwardEvent::Inbound {
                                target_id: id,
                                data: buf[..n].to_vec(),
                            });
                        }
                        Ok(_) => {}
                        Err(ref e)
                            if e.kind() == ErrorKind::TimedOut
                                || e.kind() == ErrorKind::WouldBlock => {}
                        Err(e) => {
                            if !r_stop.load(Ordering::Relaxed) {
                                r_stats.set_error(e.to_string());
                                thread::sleep(Duration::from_millis(50));
                            }
                        }
                    }
                }
            });

            let w_stop = Arc::clone(&stop);
            let w_stats = Arc::clone(&stats);
            let h_write = thread::spawn(move || {
                while !w_stop.load(Ordering::Relaxed) {
                    match out_rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(data) => match sock.send(&data) {
                            Ok(n) => {
                                w_stats.written_bytes.fetch_add(n as u64, Ordering::Relaxed);
                            }
                            Err(e) => w_stats.set_error(e.to_string()),
                        },
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            });

            Ok(RunningWorker {
                stop,
                out_tx,
                handles: vec![h_read, h_write],
            })
        }

        ForwardMode::TcpServer => {
            let listener = TcpListener::bind(address)
                .map_err(|e| format!("TCP 监听 {address} 失败: {e}"))?;
            listener
                .set_nonblocking(true)
                .map_err(|e| format!("TCP 设置非阻塞失败: {e}"))?;
            stats.connected.store(true, Ordering::Relaxed);
            let _ = event_tx.send(ForwardEvent::Notice(format!(
                "[forward] #{id} listening on {address}"
            )));

            let clients: Arc<Mutex<Vec<(u64, TcpStream)>>> = Arc::new(Mutex::new(Vec::new()));

            let a_stop = Arc::clone(&stop);
            let a_stats = Arc::clone(&stats);
            let a_clients = Arc::clone(&clients);
            let a_tx = event_tx;
            let h_accept = thread::spawn(move || {
                let mut next_client_id: u64 = 1;
                let mut client_handles: Vec<JoinHandle<()>> = Vec::new();
                while !a_stop.load(Ordering::Relaxed) {
                    client_handles.retain(|h| !h.is_finished());
                    match listener.accept() {
                        Ok((stream, peer)) => {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                            if let Ok(writer_clone) = stream.try_clone() {
                                let client_id = next_client_id;
                                next_client_id = next_client_id.wrapping_add(1);
                                if let Ok(mut list) = a_clients.lock() {
                                    list.push((client_id, writer_clone));
                                    a_stats.conns.store(list.len() as u64, Ordering::Relaxed);
                                }
                                let _ = a_tx.send(ForwardEvent::Notice(format!(
                                    "[forward] #{id} accepted {peer}"
                                )));
                                let c_stop = Arc::clone(&a_stop);
                                let c_stats = Arc::clone(&a_stats);
                                let c_clients = Arc::clone(&a_clients);
                                let c_tx = a_tx.clone();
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
                                                c_stats
                                                    .read_bytes
                                                    .fetch_add(n as u64, Ordering::Relaxed);
                                                let _ = c_tx.send(ForwardEvent::Inbound {
                                                    target_id: id,
                                                    data: buf[..n].to_vec(),
                                                });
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
                                    if disconnected
                                        && let Ok(mut list) = c_clients.lock()
                                    {
                                        list.retain(|(cid, _)| *cid != client_id);
                                        c_stats.conns.store(list.len() as u64, Ordering::Relaxed);
                                    }
                                }));
                            }
                        }
                        Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(30));
                        }
                        Err(e) => {
                            if !a_stop.load(Ordering::Relaxed) {
                                a_stats.set_error(e.to_string());
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
                if let Ok(mut list) = a_clients.lock() {
                    for (_, s) in list.drain(..) {
                        let _ = s.shutdown(Shutdown::Both);
                    }
                }
                for h in client_handles {
                    let _ = h.join();
                }
            });

            let w_stop = Arc::clone(&stop);
            let w_stats = Arc::clone(&stats);
            let w_clients = clients;
            let h_write = thread::spawn(move || {
                while !w_stop.load(Ordering::Relaxed) {
                    match out_rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(data) => {
                            let snapshot: Vec<(u64, TcpStream)> = w_clients
                                .lock()
                                .map(|list| {
                                    list.iter()
                                        .filter_map(|(cid, s)| s.try_clone().ok().map(|c| (*cid, c)))
                                        .collect()
                                })
                                .unwrap_or_default();
                            if !snapshot.is_empty() {
                                let mut failed_ids = Vec::new();
                                let mut sent_count = 0u64;
                                for (cid, mut stream) in snapshot {
                                    if stream.write_all(&data).is_ok() {
                                        sent_count += data.len() as u64;
                                    } else {
                                        let _ = stream.shutdown(Shutdown::Both);
                                        failed_ids.push(cid);
                                    }
                                }
                                if sent_count > 0 {
                                    w_stats
                                        .written_bytes
                                        .fetch_add(sent_count, Ordering::Relaxed);
                                }
                                if !failed_ids.is_empty()
                                    && let Ok(mut list) = w_clients.lock()
                                {
                                    list.retain(|(cid, s)| {
                                        if failed_ids.contains(cid) {
                                            let _ = s.shutdown(Shutdown::Both);
                                            false
                                        } else {
                                            true
                                        }
                                    });
                                    w_stats.conns.store(list.len() as u64, Ordering::Relaxed);
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            });

            Ok(RunningWorker {
                stop,
                out_tx,
                handles: vec![h_accept, h_write],
            })
        }

        ForwardMode::UdpServer => {
            let sock = UdpSocket::bind(address)
                .map_err(|e| format!("UDP 监听 {address} 失败: {e}"))?;
            let _ = sock.set_read_timeout(Some(Duration::from_millis(50)));
            let reader = sock
                .try_clone()
                .map_err(|e| format!("UDP 克隆失败: {e}"))?;
            stats.connected.store(true, Ordering::Relaxed);
            let _ = event_tx.send(ForwardEvent::Notice(format!(
                "[forward] #{id} listening on {address}"
            )));

            const MAX_UDP_PEERS: usize = 256;
            let peers: Arc<Mutex<HashMap<String, (SocketAddr, Instant)>>> =
                Arc::new(Mutex::new(HashMap::new()));

            let r_stop = Arc::clone(&stop);
            let r_stats = Arc::clone(&stats);
            let r_peers = Arc::clone(&peers);
            let r_tx = event_tx;
            let h_read = thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while !r_stop.load(Ordering::Relaxed) {
                    match reader.recv_from(&mut buf) {
                        Ok((n, addr)) if n > 0 => {
                            if let Ok(mut map) = r_peers.lock() {
                                let key = addr.to_string();
                                if !map.contains_key(&key)
                                    && map.len() >= MAX_UDP_PEERS
                                    && let Some(oldest) = map
                                        .iter()
                                        .min_by_key(|(_, (_, ts))| *ts)
                                        .map(|(k, _)| k.clone())
                                {
                                    map.remove(&oldest);
                                }
                                map.insert(key, (addr, Instant::now()));
                                r_stats.conns.store(map.len() as u64, Ordering::Relaxed);
                            }
                            r_stats.read_bytes.fetch_add(n as u64, Ordering::Relaxed);
                            let _ = r_tx.send(ForwardEvent::Inbound {
                                target_id: id,
                                data: buf[..n].to_vec(),
                            });
                        }
                        Ok(_) => {}
                        Err(ref e)
                            if e.kind() == ErrorKind::TimedOut
                                || e.kind() == ErrorKind::WouldBlock => {}
                        Err(e) => {
                            if !r_stop.load(Ordering::Relaxed) {
                                r_stats.set_error(e.to_string());
                                thread::sleep(Duration::from_millis(50));
                            }
                        }
                    }
                }
            });

            let w_stop = Arc::clone(&stop);
            let w_stats = Arc::clone(&stats);
            let w_peers = peers;
            let h_write = thread::spawn(move || {
                while !w_stop.load(Ordering::Relaxed) {
                    match out_rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(data) => {
                            let addrs: Vec<SocketAddr> = w_peers
                                .lock()
                                .map(|m| m.values().map(|(a, _)| *a).collect())
                                .unwrap_or_default();
                            for addr in addrs {
                                match sock.send_to(&data, addr) {
                                    Ok(n) => {
                                        w_stats.written_bytes.fetch_add(n as u64, Ordering::Relaxed);
                                    }
                                    Err(e) => w_stats.set_error(e.to_string()),
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            });

            Ok(RunningWorker {
                stop,
                out_tx,
                handles: vec![h_read, h_write],
            })
        }

        ForwardMode::ComPort => {
            // Allow `COM8` or `COM8:115200`
            let (port_name, baud) = match address.split_once(':') {
                Some((p, b)) => {
                    let baud = b
                        .trim()
                        .parse::<u32>()
                        .map_err(|_| format!("无效波特率: {}", b.trim()))?;
                    (p.trim(), baud)
                }
                None => (address, 115200),
            };
            let mut reader = serialport::new(port_name, baud)
                .timeout(Duration::from_millis(50))
                .open()
                .map_err(|e| format!("打开转发串口 {port_name} 失败: {e}"))?;
            let mut writer = reader
                .try_clone()
                .map_err(|e| format!("克隆转发串口失败: {e}"))?;
            stats.connected.store(true, Ordering::Relaxed);

            let r_stop = Arc::clone(&stop);
            let r_stats = Arc::clone(&stats);
            let r_tx = event_tx;
            let h_read = thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while !r_stop.load(Ordering::Relaxed) {
                    match reader.read(&mut buf) {
                        Ok(n) if n > 0 => {
                            r_stats.read_bytes.fetch_add(n as u64, Ordering::Relaxed);
                            let _ = r_tx.send(ForwardEvent::Inbound {
                                target_id: id,
                                data: buf[..n].to_vec(),
                            });
                        }
                        Ok(_) => {}
                        Err(ref e)
                            if e.kind() == ErrorKind::TimedOut
                                || e.kind() == ErrorKind::WouldBlock => {}
                        Err(e) => {
                            if !r_stop.load(Ordering::Relaxed) {
                                r_stats.connected.store(false, Ordering::Relaxed);
                                r_stats.set_error(e.to_string());
                            }
                            break;
                        }
                    }
                }
            });

            let w_stop = Arc::clone(&stop);
            let w_stats = Arc::clone(&stats);
            let h_write = thread::spawn(move || {
                while !w_stop.load(Ordering::Relaxed) {
                    match out_rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(data) => {
                            let mut off = 0usize;
                            let deadline = Instant::now() + Duration::from_secs(5);
                            let mut write_err = None;
                            while off < data.len() && !w_stop.load(Ordering::Relaxed) {
                                match writer.write(&data[off..]) {
                                    Ok(0) => {
                                        write_err = Some("串口写入返回 0".to_string());
                                        break;
                                    }
                                    Ok(n) => off += n,
                                    Err(ref e)
                                        if matches!(
                                            e.kind(),
                                            ErrorKind::TimedOut
                                                | ErrorKind::WouldBlock
                                                | ErrorKind::Interrupted
                                        ) =>
                                    {
                                        if Instant::now() >= deadline {
                                            write_err = Some("串口写入超时".to_string());
                                            break;
                                        }
                                        thread::sleep(Duration::from_millis(2));
                                    }
                                    Err(e) => {
                                        write_err = Some(e.to_string());
                                        break;
                                    }
                                }
                            }
                            if write_err.is_none() && off == data.len() {
                                let _ = writer.flush();
                                w_stats
                                    .written_bytes
                                    .fetch_add(data.len() as u64, Ordering::Relaxed);
                            } else if let Some(err) = write_err {
                                w_stats.set_error(err);
                                w_stats.connected.store(false, Ordering::Relaxed);
                                break;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            });

            Ok(RunningWorker {
                stop,
                out_tx,
                handles: vec![h_read, h_write],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tcp_server_client_forwarding() {
        let mut mgr = ForwardManager::new();
        // Bind ephemeral port first to find a free port
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = probe.local_addr().unwrap().to_string();
        drop(probe);

        let id = mgr.add(ForwardMode::TcpServer, addr.clone()).unwrap();
        let mut client = TcpStream::connect(&addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();

        // Wait briefly for accept
        thread::sleep(Duration::from_millis(80));
        mgr.broadcast(b"hello-tcp");
        let mut buf = [0u8; 32];
        let n = client.read(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"hello-tcp");

        client.write_all(b"from-client").unwrap();
        let mut got_inbound = false;
        for _ in 0..20 {
            if let Ok(ForwardEvent::Inbound { target_id, data }) =
                mgr.event_rx.recv_timeout(Duration::from_millis(100))
            {
                assert_eq!(target_id, id);
                assert_eq!(data, b"from-client");
                got_inbound = true;
                break;
            }
        }
        assert!(got_inbound);
        mgr.remove(id).unwrap();
    }
}
