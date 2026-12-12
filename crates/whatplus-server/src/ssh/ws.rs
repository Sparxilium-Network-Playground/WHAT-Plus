//! WebSocket 入口：放在反向代理（例如 Cloudflare Tunnel）後面，讓網際網路上的來源端上傳。
//!
//! 只接受 WebSocket 升級；升級後跑的是和 SSH port 完全相同的 SSH（host key、公鑰、角色），
//! 另外限制只能用來源端金鑰登入。IP 白名單檢查的是 TCP 對方（通常是代理本身）；
//! 對方在 `websocket.trustedProxies` 內時，才採信代理標頭帶的原始位址，用於個別金鑰的
//! IP 限制與紀錄。

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use whatplus_ssh::PrivateKey;
use whatplus_ssh::allow::IpAllowList;

use super::handler::{ConnHandler, Entry};
use super::{Gate, MAX_CONNECTIONS, config};
use crate::app::App;

/// WebSocket 升級要在這段時間內完成。
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn serve_on(listener: TcpListener, app: Arc<App>, host_key: PrivateKey) -> Result<()> {
    let config = Arc::new(config(host_key));
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut gate = Gate::default();

    loop {
        let (socket, peer) = match listener.accept().await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("websocket accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        if !gate.admit(&app, peer) {
            continue;
        }
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            tracing::warn!(%peer, "too many websocket connections; refused");
            continue;
        };
        let _ = socket.set_nodelay(true);
        let config = config.clone();
        let app = app.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let (io, forwarded) =
                match tokio::time::timeout(HANDSHAKE_TIMEOUT, whatplus_ssh::ws::accept(socket)).await
                {
                    Ok(Ok(v)) => v,
                    Ok(Err(e)) => {
                        tracing::debug!(%peer, "websocket handshake failed: {e}");
                        return;
                    }
                    Err(_) => {
                        tracing::debug!(%peer, "websocket handshake timed out");
                        return;
                    }
                };
            let client = client_addr(peer, forwarded, &app.settings.ws_trusted_proxies);
            let handler = ConnHandler::new(app, Some(client), Entry::WebSocket);
            match russh::server::run_stream(config, io, handler).await {
                Ok(running) => {
                    if let Err(e) = running.await {
                        tracing::debug!(%client, "websocket connection ended: {e:#}");
                    }
                }
                Err(e) => tracing::debug!(%client, "websocket ssh handshake failed: {e:#}"),
            }
        });
    }
}

/// 對方在信任的代理清單內，才使用代理標頭的位址；否則一律用 TCP 對方位址。
fn client_addr(peer: SocketAddr, forwarded: Option<IpAddr>, trusted: &IpAllowList) -> SocketAddr {
    match forwarded {
        Some(ip) if trusted.contains(peer.ip()) => SocketAddr::new(ip, 0),
        _ => peer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarded_address_only_from_trusted_proxies() {
        let trusted = IpAllowList::parse(&["172.16.0.0/12"]).unwrap();
        let proxy: SocketAddr = "172.18.0.3:5000".parse().unwrap();
        let other: SocketAddr = "192.168.1.9:5000".parse().unwrap();
        let real: IpAddr = "203.0.113.7".parse().unwrap();
        assert_eq!(client_addr(proxy, Some(real), &trusted).ip(), real);
        assert_eq!(client_addr(proxy, None, &trusted), proxy);
        assert_eq!(client_addr(other, Some(real), &trusted), other);
        assert_eq!(client_addr(proxy, Some(real), &IpAllowList::default()), proxy);
    }
}
