//! 經由 WebSocket 傳送 SSH（給網際網路上的來源端，例如透過 Cloudflare Tunnel）。
//!
//! WebSocket 只是外層的傳輸：裡面仍是完整的 SSH（host key TOFU、公鑰登入、角色），
//! 反向代理只看得到 SSH 的密文。每個 binary message 是一段 SSH 位元組串流。
//!
//! - 用戶端：[`connect`]，可帶 Cloudflare Access service token（[`AccessToken`]）。
//! - 伺服器：[`accept`]，同時回傳反向代理標頭帶的原始來源 IP。

use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};

use futures_util::{Sink, Stream};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, Uri};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Bytes, Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// 接收端單一 WebSocket message 的上限。
const MAX_MESSAGE: usize = 1 << 20;
/// 送出時每個 message 最多這麼多位元組；russh 一次寫入的量可能遠超過 [`MAX_MESSAGE`]，
/// 分段後由 `write_all` 繼續送。
const WRITE_CHUNK: usize = 64 * 1024;

/// Cloudflare Access service token。`Debug` 不會印出 secret。
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken {
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccessToken")
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .finish()
    }
}

/// 經由 WebSocket 連線的目標。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tunnel {
    /// 已正規化的 `wss://` 網址（`ws://` 只允許本機位址，供測試與本機代理使用）。
    pub url: String,
    pub access: Option<AccessToken>,
}

/// 把使用者輸入的位址轉成 WebSocket 網址。
///
/// - `example.com` → `wss://example.com/`
/// - `https://example.com/path` → `wss://example.com/path`
/// - `wss://…` 原樣使用
/// - `ws://` 只允許 localhost／loopback，避免 token 以明文經過網路。
pub fn normalize_url(input: &str) -> Result<String, String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("the server address is empty".into());
    }
    if raw.contains(char::is_whitespace) {
        return Err("the server address must not contain spaces".into());
    }
    let with_scheme = if let Some(rest) = raw.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if raw.starts_with("wss://") || raw.starts_with("ws://") {
        raw.to_string()
    } else if raw.contains("://") {
        return Err(format!("unsupported address {raw}; use a host name or a wss:// URL"));
    } else {
        format!("wss://{raw}")
    };
    let uri: Uri = with_scheme
        .parse()
        .map_err(|_| format!("invalid address {raw}"))?;
    let host = uri.host().unwrap_or("");
    if host.is_empty() {
        return Err(format!("invalid address {raw}"));
    }
    if uri.scheme_str() == Some("ws") && !is_loopback(host) {
        return Err("ws:// (without TLS) is only allowed for localhost; use wss://".into());
    }
    let path = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
    let authority = uri.authority().map(|a| a.as_str()).unwrap_or(host);
    Ok(format!(
        "{}://{authority}{}",
        uri.scheme_str().unwrap_or("wss"),
        if path.is_empty() { "/" } else { path }
    ))
}

fn is_loopback(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE))
}

/// WebSocket 連線失敗的原因（已整理成給使用者看的英文訊息）。
#[derive(Debug, thiserror::Error)]
pub enum TunnelError {
    #[error("{0}")]
    Rejected(String),
    #[error("{0}")]
    Network(String),
}

/// 用戶端：開啟 WebSocket 連線。
pub async fn connect(
    tunnel: &Tunnel,
    user_agent: &str,
) -> Result<WsIo<MaybeTlsStream<TcpStream>>, TunnelError> {
    let mut request = tunnel
        .url
        .as_str()
        .into_client_request()
        .map_err(|e| TunnelError::Network(format!("invalid address {}: {e}", tunnel.url)))?;
    let headers = request.headers_mut();
    let value = |s: &str| {
        HeaderValue::from_str(s)
            .map_err(|_| TunnelError::Rejected("the access token contains invalid characters".into()))
    };
    if let Ok(ua) = HeaderValue::from_str(user_agent) {
        headers.insert("user-agent", ua);
    }
    if let Some(access) = &tunnel.access {
        headers.insert("cf-access-client-id", value(&access.client_id)?);
        headers.insert("cf-access-client-secret", value(&access.client_secret)?);
    }
    match tokio_tungstenite::connect_async_with_config(request, Some(ws_config()), true).await {
        Ok((stream, _)) => Ok(WsIo::new(stream)),
        Err(e) => Err(describe(e)),
    }
}

fn describe(e: WsError) -> TunnelError {
    match e {
        WsError::Http(response) => {
            let status = response.status();
            let code = status.as_u16();
            TunnelError::Rejected(match code {
                401 | 403 => format!(
                    "HTTP {code}: the tunnel rejected the request. Check the Cloudflare Access \
                     service token and that the Access policy allows it (Service Auth)"
                ),
                300..=399 => format!(
                    "HTTP {code}: the tunnel redirected to a login page. Set a Cloudflare Access \
                     service token, and make sure the Access policy uses Service Auth"
                ),
                502..=504 => format!(
                    "HTTP {code}: the tunnel could not reach the server (is websocket.port enabled \
                     and the tunnel pointing at it?)"
                ),
                _ => format!(
                    "HTTP {code}: no WebSocket entry at this address (check the URL and the \
                     tunnel's public hostname)"
                ),
            })
        }
        WsError::Io(io) => TunnelError::Network(io.to_string()),
        WsError::Tls(tls) => TunnelError::Network(format!("TLS error: {tls}")),
        WsError::Url(url) => TunnelError::Network(format!("invalid address: {url}")),
        other => TunnelError::Network(other.to_string()),
    }
}

/// 伺服器：接受 WebSocket 升級。回傳 `CF-Connecting-IP`（或 `X-Forwarded-For` 第一個）
/// 標頭的位址；呼叫端只能在連線來自信任的反向代理時採信。
// callback 的回傳型別由 tungstenite 決定。
#[allow(clippy::result_large_err)]
pub async fn accept<S>(stream: S) -> Result<(WsIo<S>, Option<IpAddr>), WsError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let forwarded = Arc::new(Mutex::new(None));
    let seen = forwarded.clone();
    let callback = move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        *seen.lock().unwrap() = forwarded_ip(req);
        Ok(resp)
    };
    let ws =
        tokio_tungstenite::accept_hdr_async_with_config(stream, callback, Some(ws_config())).await?;
    let ip = *forwarded.lock().unwrap();
    Ok((WsIo::new(ws), ip))
}

fn forwarded_ip(req: &Request) -> Option<IpAddr> {
    let header = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok());
    if let Some(ip) = header("cf-connecting-ip").and_then(|v| v.trim().parse().ok()) {
        return Some(ip);
    }
    header("x-forwarded-for")
        .and_then(|v| v.split(',').next())
        .and_then(|v| v.trim().parse().ok())
}

/// 把 WebSocket 包成位元組串流，讓 russh 直接在上面跑。
///
/// russh 只呼叫 `write_all`、不呼叫 `flush`，所以每次寫入後立刻嘗試送出；
/// 送不完的部分在下一次讀寫時繼續送。
pub struct WsIo<S> {
    inner: WebSocketStream<S>,
    pending: Bytes,
    unflushed: bool,
}

impl<S> WsIo<S> {
    fn new(inner: WebSocketStream<S>) -> Self {
        Self {
            inner,
            pending: Bytes::new(),
            unflushed: false,
        }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> WsIo<S> {
    /// 嘗試送出緩衝中的資料；`Pending` 時保留旗標，下次再試。
    fn try_flush(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        if self.unflushed {
            match Pin::new(&mut self.inner).poll_flush(cx) {
                Poll::Ready(Ok(())) => self.unflushed = false,
                Poll::Ready(Err(e)) => return Err(to_io(e)),
                Poll::Pending => {}
            }
        }
        Ok(())
    }
}

fn to_io(e: WsError) -> io::Error {
    match e {
        WsError::Io(e) => e,
        WsError::ConnectionClosed | WsError::AlreadyClosed => {
            io::Error::new(io::ErrorKind::BrokenPipe, "websocket closed")
        }
        other => io::Error::other(other),
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncRead for WsIo<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.try_flush(cx)?;
        loop {
            if !self.pending.is_empty() {
                let n = self.pending.len().min(buf.remaining());
                let chunk = self.pending.split_to(n);
                buf.put_slice(&chunk);
                return Poll::Ready(Ok(()));
            }
            match ready!(Pin::new(&mut self.inner).poll_next(cx)) {
                Some(Ok(Message::Binary(data))) => self.pending = data,
                // ping 由 tungstenite 自動回 pong；其他控制訊息忽略。
                Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
                Some(Ok(Message::Text(_))) => {
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "unexpected text message",
                    )));
                }
                Some(Ok(Message::Close(_))) | None => return Poll::Ready(Ok(())),
                Some(Err(e)) => return Poll::Ready(Err(to_io(e))),
            }
        }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncWrite for WsIo<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let mut sink = Pin::new(&mut self.inner);
        ready!(sink.as_mut().poll_ready(cx)).map_err(to_io)?;
        let n = buf.len().min(WRITE_CHUNK);
        sink.start_send(Message::Binary(Bytes::copy_from_slice(&buf[..n])))
            .map_err(to_io)?;
        self.unflushed = true;
        self.try_flush(cx)?;
        Poll::Ready(Ok(n))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(Pin::new(&mut self.inner).poll_flush(cx)).map_err(to_io)?;
        self.unflushed = false;
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match ready!(Pin::new(&mut self.inner).poll_close(cx)) {
            Ok(()) | Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => Poll::Ready(Ok(())),
            Err(e) => Poll::Ready(Err(to_io(e))),
        }
    }
}

#[cfg(test)]
mod tests;
