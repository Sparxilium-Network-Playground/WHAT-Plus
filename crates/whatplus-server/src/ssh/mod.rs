//! SSH 服務：自己接受 TCP 連線，先檢查 IP 白名單，通過才交給 russh 握手。
//!
//! 另有可選的 WebSocket 入口（[`ws`]）：同一套 SSH 跑在 WebSocket 裡，只接受來源端金鑰。

mod handler;
mod session;
mod ws;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use russh::MethodKind;
use russh::server::Config;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use whatplus_ssh::PrivateKey;

use crate::app::App;
use crate::db::runtime;
use handler::{ConnHandler, Entry};

/// 同時連線數上限。
const MAX_CONNECTIONS: usize = 32;

fn config(host_key: PrivateKey) -> Config {
    Config {
        methods: (&[MethodKind::PublicKey][..]).into(),
        keys: vec![host_key],
        auth_rejection_time: Duration::from_secs(1),
        auth_rejection_time_initial: Some(Duration::from_millis(50)),
        max_auth_attempts: 3,
        inactivity_timeout: Some(Duration::from_secs(900)),
        keepalive_interval: Some(Duration::from_secs(60)),
        nodelay: true,
        ..Default::default()
    }
}

pub async fn serve(app: Arc<App>, host_key: PrivateKey) -> Result<()> {
    let addr = format!("{}:{}", app.settings.listen, app.settings.port);
    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("cannot listen on {addr}"))?;
    tracing::info!("SSH service listening on {addr}");
    let ssh = serve_on(listener, app.clone(), host_key.clone());
    let Some(ws_port) = app.settings.ws_port else {
        return ssh.await;
    };
    let ws_addr = format!("{}:{ws_port}", app.settings.ws_listen);
    let ws_listener = TcpListener::bind(&ws_addr)
        .await
        .with_context(|| format!("cannot listen on {ws_addr} (websocket.port)"))?;
    tracing::info!("WebSocket entry listening on {ws_addr} (agent keys only)");
    tokio::select! {
        r = ssh => r,
        r = ws::serve_on(ws_listener, app, host_key) => r,
    }
}

pub async fn serve_on(listener: TcpListener, app: Arc<App>, host_key: PrivateKey) -> Result<()> {
    let config = Arc::new(config(host_key));
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut gate = Gate::default();

    loop {
        let (socket, peer) = match listener.accept().await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        if !gate.admit(&app, peer) {
            continue; // socket 在這裡被 drop，連線直接關閉
        }
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            tracing::warn!(%peer, "too many connections; refused");
            continue;
        };
        let _ = socket.set_nodelay(true);
        let config = config.clone();
        let handler = ConnHandler::new(app.clone(), Some(peer), Entry::Direct);
        tokio::spawn(async move {
            let _permit = permit;
            match russh::server::run_stream(config, socket, handler).await {
                Ok(running) => {
                    if let Err(e) = running.await {
                        tracing::debug!(%peer, "connection ended: {e:#}");
                    }
                }
                Err(e) => tracing::debug!(%peer, "handshake failed: {e:#}"),
            }
        });
    }
}

/// 連線進來時的第一道檢查：沒有 admin 金鑰時全部拒絕，TCP 來源位址要在白名單內。
#[derive(Default)]
struct Gate {
    warned_no_admin: bool,
    last_refused: Option<(std::net::IpAddr, std::time::Instant)>,
}

impl Gate {
    fn admit(&mut self, app: &App, peer: std::net::SocketAddr) -> bool {
        let auth = app.auth.current();
        if !auth.has_admin() {
            if !self.warned_no_admin {
                tracing::warn!(
                    "no admin key is registered; refusing all connections (add one in the admin TUI)"
                );
                self.warned_no_admin = true;
            }
            return false;
        }
        self.warned_no_admin = false;
        if !auth.ip_allowed(peer.ip()) {
            tracing::warn!(%peer, "connection from an address outside the allowlist was refused");
            note_refused(app, peer.ip(), &mut self.last_refused);
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests;

/// 記下最近一次被白名單拒絕的位址，給 TUI 的 System status 與安裝精靈顯示
/// （Docker Desktop 上看到的位址常常不是對方電腦的 IP）。同一個位址每分鐘最多寫一次，
/// 避免大量連線造成大量寫入。
fn note_refused(
    app: &App,
    ip: std::net::IpAddr,
    last: &mut Option<(std::net::IpAddr, std::time::Instant)>,
) {
    if let Some((prev, at)) = last
        && *prev == ip
        && at.elapsed() < Duration::from_secs(60)
    {
        return;
    }
    *last = Some((ip, std::time::Instant::now()));
    let value = format!(
        "{ip} at {}",
        jiff::Timestamp::now()
            .round(jiff::Unit::Second)
            .unwrap_or_else(|_| jiff::Timestamp::now())
    );
    if let Err(e) = app.store.runtime_set(runtime::LAST_REFUSED, &value) {
        tracing::warn!("cannot record the refused address: {e:#}");
    }
}
