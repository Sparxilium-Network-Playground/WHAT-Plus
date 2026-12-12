use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

use super::*;

#[test]
fn normalizes_addresses() {
    assert_eq!(normalize_url("ex.com").unwrap(), "wss://ex.com/");
    assert_eq!(normalize_url(" https://ex.com/w ").unwrap(), "wss://ex.com/w");
    assert_eq!(normalize_url("wss://ex.com:8443/a?b=1").unwrap(), "wss://ex.com:8443/a?b=1");
    assert_eq!(normalize_url("ws://127.0.0.1:9/").unwrap(), "ws://127.0.0.1:9/");
    assert_eq!(normalize_url("ws://localhost:9").unwrap(), "ws://localhost:9/");
    assert!(normalize_url("ws://ex.com/").is_err(), "plain ws only for loopback");
    assert!(normalize_url("http://ex.com/").is_err());
    assert!(normalize_url("").is_err());
    assert!(normalize_url("ex .com").is_err());
}

#[test]
fn token_debug_hides_secret() {
    let t = AccessToken {
        client_id: "id.access".into(),
        client_secret: "very-secret".into(),
    };
    let text = format!("{t:?}");
    assert!(text.contains("id.access"));
    assert!(!text.contains("very-secret"));
}

#[test]
fn forwarded_ip_prefers_cloudflare_header() {
    let req = Request::builder()
        .header("x-forwarded-for", "203.0.113.5, 10.0.0.1")
        .body(())
        .unwrap();
    assert_eq!(forwarded_ip(&req), Some("203.0.113.5".parse().unwrap()));
    let req = Request::builder()
        .header("cf-connecting-ip", "198.51.100.7")
        .header("x-forwarded-for", "203.0.113.5")
        .body(())
        .unwrap();
    assert_eq!(forwarded_ip(&req), Some("198.51.100.7".parse().unwrap()));
    let req = Request::builder().header("cf-connecting-ip", "junk").body(()).unwrap();
    assert_eq!(forwarded_ip(&req), None);
}

#[tokio::test]
#[allow(clippy::result_large_err)]
async fn sends_access_headers_and_carries_bytes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let seen_server = seen.clone();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let callback = move |req: &Request, resp: Response| {
            let mut out = seen_server.lock().unwrap();
            for (k, v) in req.headers() {
                out.push((k.to_string(), v.to_str().unwrap_or("").to_string()));
            }
            Ok(resp)
        };
        let ws = tokio_tungstenite::accept_hdr_async(socket, callback).await.unwrap();
        let mut io = WsIo::new(ws);
        let mut buf = [0u8; 5];
        io.read_exact(&mut buf).await.unwrap();
        io.write_all(&buf).await.unwrap();
        io.write_all(b" back").await.unwrap();
        // 一次寫入超過單一 message 上限的資料，要能分段送達。
        let mut big = vec![0u8; 3 * MAX_MESSAGE];
        io.read_exact(&mut big).await.unwrap();
        assert!(big.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8));
        io.flush().await.unwrap();
        io.shutdown().await.unwrap();
    });

    let tunnel = Tunnel {
        url: format!("ws://127.0.0.1:{port}/"),
        access: Some(AccessToken {
            client_id: "abc.access".into(),
            client_secret: "s3cret".into(),
        }),
    };
    let mut io = connect(&tunnel, "whatplus-test/1").await.unwrap();
    io.write_all(b"hello").await.unwrap();
    let big: Vec<u8> = (0..3 * MAX_MESSAGE).map(|i| (i % 251) as u8).collect();
    io.write_all(&big).await.unwrap();
    io.flush().await.unwrap();
    let mut got = Vec::new();
    io.read_to_end(&mut got).await.unwrap();
    assert_eq!(got, b"hello back");
    server.await.unwrap();

    let headers = seen.lock().unwrap().clone();
    let get = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    assert_eq!(get("cf-access-client-id").as_deref(), Some("abc.access"));
    assert_eq!(get("cf-access-client-secret").as_deref(), Some("s3cret"));
    assert_eq!(get("user-agent").as_deref(), Some("whatplus-test/1"));
}

#[tokio::test]
async fn access_denied_is_reported_clearly() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = socket.read(&mut buf).await;
        let _ = socket
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
            .await;
    });
    let tunnel = Tunnel {
        url: format!("ws://127.0.0.1:{port}/"),
        access: None,
    };
    let Err(TunnelError::Rejected(msg)) = connect(&tunnel, "t").await else {
        panic!("expected a rejection");
    };
    assert!(msg.contains("403"), "{msg}");
    assert!(msg.contains("service token"), "{msg}");
}
