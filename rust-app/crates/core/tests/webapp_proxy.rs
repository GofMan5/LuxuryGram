#![forbid(unsafe_code)]
//! Integration tests for `WebAppLoopbackProxy`: self-tunnel `403` rejection, `16 KiB` header cap
//! (`431`), `128` active tunnel cap (`503`), HTTP/`CONNECT` + TLS `ClientHello` split, and `DoH` cache.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use luxurygram_core::{
    DnsCache, MAX_DNS_CACHE_ENTRIES, MAX_HTTP_HEADER_BYTES, MAX_WEBAPP_PROXY_SESSIONS,
    WebAppLoopbackProxy, WebAppProxyConfig, builtin_fallback_ip, parse_http_forward_request,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn unwrap_ok<T, E: core::fmt::Display>(res: Result<T, E>, context: &str) -> T {
    match res {
        Ok(val) => val,
        Err(err) => panic!("{context}: {err}"),
    }
}

fn run_async<F, T>(fut: F) -> T
where
    F: Future<Output = T>,
{
    let rt = unwrap_ok(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build(),
        "build tokio rt",
    );
    rt.block_on(fut)
}

async fn read_http_response_head(stream: &mut TcpStream, step: &str) -> String {
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0_u8; 256];
    for _ in 0..16 {
        let n = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut chunk))
            .await
            .unwrap_or_else(|_| panic!("timeout waiting for proxy response at {step}"))
            .unwrap_or_else(|e| panic!("read proxy response failed at {step}: {e}"));
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[test]
fn webapp_proxy_rejects_self_tunnel_403_and_oversized_headers_431() {
    run_async(async {
        let proxy = unwrap_ok(
            WebAppLoopbackProxy::start(WebAppProxyConfig::default()).await,
            "start proxy",
        );
        let addr = proxy.listen_addr();
        assert_eq!(
            addr.ip(),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            "strict loopback bind"
        );

        let mut self_conn = unwrap_ok(TcpStream::connect(addr).await, "connect for 403");
        let self_req = format!("CONNECT {addr} HTTP/1.1\r\nHost: {addr}\r\n\r\n");
        unwrap_ok(
            self_conn.write_all(self_req.as_bytes()).await,
            "write CONNECT",
        );
        let self_resp = read_http_response_head(&mut self_conn, "403 self-tunnel").await;
        assert!(
            self_resp.starts_with("HTTP/1.1 403 Forbidden"),
            "self-tunnel returns 403: {self_resp}"
        );

        let mut big_conn = unwrap_ok(TcpStream::connect(addr).await, "connect for 431");
        let pad = "a".repeat(MAX_HTTP_HEADER_BYTES + 256);
        let big_req = format!("GET http://127.0.0.1:9/ HTTP/1.1\r\nX-Big: {pad}\r\n\r\n");
        unwrap_ok(
            big_conn.write_all(big_req.as_bytes()).await,
            "write big header",
        );
        let big_resp = read_http_response_head(&mut big_conn, "431 header cap").await;
        assert!(
            big_resp.starts_with("HTTP/1.1 431"),
            "oversized header returns 431: {big_resp}"
        );

        proxy.shutdown();
    });
}

#[test]
fn webapp_proxy_enforces_128_session_cap_and_relays_connect_tls_split() {
    run_async(async {
        let echo_listener = unwrap_ok(
            TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await,
            "bind mock upstream",
        );
        let target_addr = unwrap_ok(echo_listener.local_addr(), "upstream local_addr");
        let server_task = tokio::spawn(async move {
            while let Ok((mut sock, _)) = echo_listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0_u8; 64];
                    while let Ok(n) = sock.read(&mut buf).await {
                        if n == 0 {
                            break;
                        }
                        if sock.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                });
            }
        });

        let proxy = unwrap_ok(
            WebAppLoopbackProxy::start(WebAppProxyConfig::default()).await,
            "start proxy",
        );
        let addr = proxy.listen_addr();

        let mut active_conns = Vec::with_capacity(MAX_WEBAPP_PROXY_SESSIONS);
        for slot in 0..MAX_WEBAPP_PROXY_SESSIONS {
            let mut client = unwrap_ok(TcpStream::connect(addr).await, "open tunnel slot");
            let req = format!("CONNECT {target_addr} HTTP/1.1\r\nHost: {target_addr}\r\n\r\n");
            unwrap_ok(client.write_all(req.as_bytes()).await, "send CONNECT");
            let resp = read_http_response_head(&mut client, &format!("slot {slot}")).await;
            assert!(
                resp.contains("200 Connection Established"),
                "tunnel established: {resp}"
            );
            active_conns.push(client);
        }

        let mut overflow = unwrap_ok(TcpStream::connect(addr).await, "129th connection");
        let overflow_resp = read_http_response_head(&mut overflow, "129th 503").await;
        assert!(
            overflow_resp.starts_with("HTTP/1.1 503"),
            "129th returns 503: {overflow_resp}"
        );

        drop(active_conns);
        for _ in 0..80 {
            if proxy.active_sessions() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            proxy.active_sessions(),
            0,
            "dropped tunnels must release permits"
        );

        let mut tls_client = unwrap_ok(TcpStream::connect(addr).await, "TLS relay connection");
        let req = format!("CONNECT {target_addr} HTTP/1.1\r\nHost: {target_addr}\r\n\r\n");
        unwrap_ok(
            tls_client.write_all(req.as_bytes()).await,
            "CONNECT for TLS",
        );
        let established = read_http_response_head(&mut tls_client, "TLS CONNECT 200").await;
        assert!(
            established.contains("200 Connection Established"),
            "freed slot connects"
        );
        let client_hello = [
            0x16_u8, 0x03, 0x01, 0x00, 0x05, 0x01, 0xAA, 0xBB, 0xCC, 0xDD,
        ];
        unwrap_ok(
            tls_client.write_all(&client_hello).await,
            "write ClientHello",
        );
        let mut echoed = vec![0_u8; client_hello.len()];
        unwrap_ok(
            tokio::time::timeout(Duration::from_secs(2), tls_client.read_exact(&mut echoed)).await,
            "echo timeout",
        )
        .unwrap_or_else(|e| panic!("echo read failed: {e}"));
        assert_eq!(echoed, client_hello, "split TLS ClientHello arrives intact");

        proxy.shutdown();
        server_task.abort();
    });
}

#[test]
fn webapp_proxy_forward_header_rewriting_and_dns_cache() {
    let raw = b"GET http://example.com:8080/miniapp HTTP/1.1\r\nHost: example.com:8080\r\nProxy-Connection: keep-alive\r\nProxy-Authorization: Basic x\r\n\r\n";
    let parsed = unwrap_ok(parse_http_forward_request(raw), "parse forward request");
    let rewritten = String::from_utf8_lossy(&parsed.rewritten_head);
    assert!(
        rewritten.starts_with("GET /miniapp HTTP/1.1\r\n")
            && !rewritten.to_ascii_lowercase().contains("proxy-connection:")
            && !rewritten
                .to_ascii_lowercase()
                .contains("proxy-authorization:"),
        "forward proxy rewrites path and strips proxy headers"
    );

    let now = Instant::now();
    let mut dns = DnsCache::default();
    dns.insert("low.example", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)], 1, now);
    assert!(
        dns.get_fresh("low.example", now + Duration::from_secs(25))
            .is_some(),
        "30s floor clamp"
    );
    for i in 0..=MAX_DNS_CACHE_ENTRIES {
        dns.insert(
            &format!("h{i}.example"),
            vec![IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4))],
            120,
            now,
        );
    }
    assert_eq!(dns.len(), MAX_DNS_CACHE_ENTRIES, "512-entry cap enforced");
    assert!(
        builtin_fallback_ip("web.telegram.org").is_some(),
        "Telegram fallback IP resolves"
    );
}
