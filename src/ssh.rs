use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use russh::ChannelMsg;
use russh::client;
use russh::keys::{PrivateKeyWithHashAlg, load_secret_key};

use crate::network::{NetConfig, NetEvent};

struct SshClientHandler;

impl client::Handler for SshClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // Embedded boards frequently re-flash and regenerate host keys.
        Ok(true)
    }
}

pub fn open_ssh(
    cfg: &NetConfig,
    event_tx: Sender<NetEvent>,
    cmd_rx: Receiver<Vec<u8>>,
    stop_flag: Arc<AtomicBool>,
) -> Result<Vec<JoinHandle<()>>, String> {
    let user = if cfg.ssh_user.trim().is_empty() {
        "root".to_string()
    } else {
        cfg.ssh_user.trim().to_string()
    };
    let password = cfg.ssh_password.clone();
    let key_path = cfg.ssh_key_path.trim().to_string();
    let addr = cfg.address();
    let timeout = Duration::from_secs(cfg.connect_timeout_secs.max(1));
    let cols = u32::from(cfg.term_cols.max(1));
    let rows = u32::from(cfg.term_rows.max(1));

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();

    let handle = thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("创建 SSH 运行时失败: {e}")));
                return;
            }
        };

        rt.block_on(async move {
            let ssh_cfg = Arc::new(client::Config {
                inactivity_timeout: Some(Duration::from_secs(3600)),
                ..Default::default()
            });

            let mut session = match tokio::time::timeout(
                timeout,
                client::connect(ssh_cfg, &addr, SshClientHandler),
            )
            .await
            {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    let _ = ready_tx.send(Err(format!("SSH 连接 {addr} 失败: {e}")));
                    return;
                }
                Err(_) => {
                    let _ = ready_tx.send(Err(format!("SSH 连接 {addr} 超时")));
                    return;
                }
            };

            let mut authenticated = false;
            if !key_path.is_empty() {
                let pass_opt = if password.is_empty() {
                    None
                } else {
                    Some(password.as_str())
                };
                match load_secret_key(&key_path, pass_opt) {
                    Ok(key_pair) => {
                        let hash_alg = session
                            .best_supported_rsa_hash()
                            .await
                            .ok()
                            .flatten()
                            .flatten();
                        match tokio::time::timeout(
                            timeout,
                            session.authenticate_publickey(
                                &user,
                                PrivateKeyWithHashAlg::new(Arc::new(key_pair), hash_alg),
                            ),
                        )
                        .await
                        {
                            Ok(Ok(res)) if res.success() => authenticated = true,
                            Ok(Ok(_)) => {}
                            Ok(Err(e)) => {
                                let _ = ready_tx.send(Err(format!("SSH 私钥认证失败: {e}")));
                                return;
                            }
                            Err(_) => {
                                let _ = ready_tx.send(Err("SSH 私钥认证超时".to_string()));
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("读取私钥 {key_path} 失败: {e}")));
                        return;
                    }
                }
            }

            if !authenticated {
                match tokio::time::timeout(timeout, session.authenticate_password(&user, &password))
                    .await
                {
                    Ok(Ok(res)) if res.success() => authenticated = true,
                    Ok(Ok(_)) => {
                        let _ = ready_tx.send(Err(
                            "SSH 认证失败（用户名或密码/私钥错误）".to_string(),
                        ));
                        return;
                    }
                    Ok(Err(e)) => {
                        let _ = ready_tx.send(Err(format!("SSH 认证错误: {e}")));
                        return;
                    }
                    Err(_) => {
                        let _ = ready_tx.send(Err("SSH 密码认证超时".to_string()));
                        return;
                    }
                }
            }

            if !authenticated {
                let _ = ready_tx.send(Err("SSH 认证未通过".to_string()));
                return;
            }

            let mut channel =
                match tokio::time::timeout(timeout, session.channel_open_session()).await {
                    Ok(Ok(c)) => c,
                    Ok(Err(e)) => {
                        let _ = ready_tx.send(Err(format!("打开 SSH 会话通道失败: {e}")));
                        return;
                    }
                    Err(_) => {
                        let _ = ready_tx.send(Err("打开 SSH 会话通道超时".to_string()));
                        return;
                    }
                };

            match tokio::time::timeout(
                timeout,
                channel.request_pty(true, "xterm-256color", cols, rows, 0, 0, &[]),
            )
            .await
            {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    let _ = ready_tx.send(Err(format!("请求 SSH PTY 失败: {e}")));
                    return;
                }
                Err(_) => {
                    let _ = ready_tx.send(Err("请求 SSH PTY 超时".to_string()));
                    return;
                }
            }

            match tokio::time::timeout(timeout, channel.request_shell(true)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    let _ = ready_tx.send(Err(format!("启动 SSH Shell 失败: {e}")));
                    return;
                }
                Err(_) => {
                    let _ = ready_tx.send(Err("启动 SSH Shell 超时".to_string()));
                    return;
                }
            }

            let _ = ready_tx.send(Ok(()));

            let mut tick = tokio::time::interval(Duration::from_millis(15));
            loop {
                if stop_flag.load(Ordering::Relaxed) {
                    let _ =
                        tokio::time::timeout(Duration::from_millis(300), channel.eof()).await;
                    let _ =
                        tokio::time::timeout(Duration::from_millis(300), channel.close()).await;
                    break;
                }

                while let Ok(data) = cmd_rx.try_recv() {
                    if let Err(e) = channel.data_bytes(data).await {
                        let _ = event_tx.send(NetEvent::Disconnected(format!(
                            "SSH 发送失败: {e}"
                        )));
                        return;
                    }
                }

                tokio::select! {
                    msg = channel.wait() => {
                        match msg {
                            Some(ChannelMsg::Data { data }) => {
                                let _ = event_tx.send(NetEvent::Data(data.to_vec()));
                            }
                            Some(ChannelMsg::ExtendedData { data, .. }) => {
                                let _ = event_tx.send(NetEvent::Data(data.to_vec()));
                            }
                            Some(ChannelMsg::Eof | ChannelMsg::Close) | None => {
                                let _ = event_tx.send(NetEvent::Disconnected(
                                    "SSH 会话已结束".to_string(),
                                ));
                                break;
                            }
                            Some(ChannelMsg::ExitStatus { exit_status }) => {
                                let _ = event_tx.send(NetEvent::Notice(format!(
                                    "SSH 进程退出 (status={exit_status})"
                                )));
                            }
                            _ => {}
                        }
                    }
                    _ = tick.tick() => {}
                }
            }
        });
    });

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(vec![handle]),
        Ok(Err(e)) => {
            let _ = handle.join();
            Err(e)
        }
        Err(_) => {
            let _ = handle.join();
            Err("SSH 连接线程意外退出".to_string())
        }
    }
}
