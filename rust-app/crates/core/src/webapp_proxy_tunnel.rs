//! Asynchronous accept loop, HTTP/`CONNECT` parsing dispatch, upstream SOCKS5/HTTP
//! tunneling, and DPI-bypass TLS `ClientHello` split relay.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::{Mutex, RwLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore};

use crate::webapp_proxy::{
    CLIENT_HELLO_SPLIT_DELAY_MS, CLIENT_HELLO_SPLIT_OFFSET, CONNECT_TIMEOUT_MS, IDLE_TIMEOUT_MS,
    MAX_HTTP_HEADER_BYTES, WebAppProxyConfig, WebAppRoute, choose_webapp_route, is_self_tunnel,
    parse_http_connect_target, parse_http_forward_request, should_split_tls_client_hello,
};
use crate::webapp_proxy_dns::{DnsCache, resolve_ips};

#[derive(Debug, Clone, Copy)]
pub(crate) enum ProxyAbort {
    Failed,
}

#[derive(Clone)]
pub(crate) struct AcceptLoopContext {
    pub(crate) listen_port: u16,
    pub(crate) config: Arc<RwLock<WebAppProxyConfig>>,
    pub(crate) dns_cache: Arc<Mutex<DnsCache>>,
    pub(crate) http_client: reqwest::Client,
    pub(crate) session_sem: Arc<Semaphore>,
    pub(crate) active_sessions: Arc<AtomicUsize>,
    pub(crate) shutdown_flag: Arc<AtomicBool>,
    pub(crate) shutdown_notify: Arc<Notify>,
}

pub(crate) async fn run_accept_loop(listener: TcpListener, ctx: AcceptLoopContext) {
    loop {
        if ctx.shutdown_flag.load(Ordering::Acquire) {
            break;
        }
        let accepted = tokio::select! {
            () = ctx.shutdown_notify.notified() => break,
            res = listener.accept() => res,
        };
        let Ok((mut client, _peer)) = accepted else {
            break;
        };
        let Ok(permit) = Arc::clone(&ctx.session_sem).try_acquire_owned() else {
            send_error_and_close(
                &mut client,
                b"HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n",
            )
            .await;
            continue;
        };

        let task_ctx = ctx.clone();
        task_ctx.active_sessions.fetch_add(1, Ordering::AcqRel);
        tokio::spawn(async move {
            let _permit = permit;
            let _ = handle_client_session(client, &task_ctx).await;
            task_ctx.active_sessions.fetch_sub(1, Ordering::AcqRel);
        });
    }
}

async fn send_error_and_close(client: &mut TcpStream, response: &[u8]) {
    let _ = client.write_all(response).await;
    let _ = client.flush().await;
    let _ = client.shutdown().await;
}

async fn handle_client_session(
    mut client: TcpStream,
    ctx: &AcceptLoopContext,
) -> Result<(), ProxyAbort> {
    let Ok((raw_head, trailing)) = read_http_head(&mut client).await else {
        send_error_and_close(
            &mut client,
            b"HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n",
        )
        .await;
        return Err(ProxyAbort::Failed);
    };
    let head_str = core::str::from_utf8(&raw_head).map_err(|_| ProxyAbort::Failed)?;
    let first_line = head_str.split("\r\n").next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target_raw = parts.next().unwrap_or("");
    let config = ctx.config.read().clone();
    let route = choose_webapp_route(&config);

    if method.eq_ignore_ascii_case("CONNECT") {
        let Ok(target) = parse_http_connect_target(target_raw) else {
            send_error_and_close(
                &mut client,
                b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n",
            )
            .await;
            return Err(ProxyAbort::Failed);
        };
        if is_self_tunnel(&target.host, target.port, ctx.listen_port) {
            send_error_and_close(
                &mut client,
                b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n",
            )
            .await;
            return Err(ProxyAbort::Failed);
        }
        let Ok(mut upstream) = open_route_stream(&target, &route, &config, ctx).await else {
            send_error_and_close(
                &mut client,
                b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n",
            )
            .await;
            return Err(ProxyAbort::Failed);
        };
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await
            .map_err(|_| ProxyAbort::Failed)?;
        if !trailing.is_empty() {
            write_maybe_split(&mut upstream, &trailing, &route).await?;
        }
        relay_streams(client, upstream, &route).await
    } else {
        let Ok(parsed) = parse_http_forward_request(&raw_head) else {
            send_error_and_close(
                &mut client,
                b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n",
            )
            .await;
            return Err(ProxyAbort::Failed);
        };
        if is_self_tunnel(&parsed.target.host, parsed.target.port, ctx.listen_port) {
            send_error_and_close(
                &mut client,
                b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n",
            )
            .await;
            return Err(ProxyAbort::Failed);
        }
        let Ok(mut upstream) = connect_target(&parsed.target, &config, ctx).await else {
            send_error_and_close(
                &mut client,
                b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n",
            )
            .await;
            return Err(ProxyAbort::Failed);
        };
        upstream
            .write_all(&parsed.rewritten_head)
            .await
            .map_err(|_| ProxyAbort::Failed)?;
        if !trailing.is_empty() {
            upstream
                .write_all(&trailing)
                .await
                .map_err(|_| ProxyAbort::Failed)?;
        }
        relay_streams(client, upstream, &WebAppRoute::DirectPlain).await
    }
}

async fn read_http_head(client: &mut TcpStream) -> Result<(Vec<u8>, Vec<u8>), ProxyAbort> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = vec![0_u8; 2048];
    loop {
        if let Some(pos) = buf.windows(4).position(|win| win == b"\r\n\r\n") {
            let trailing = buf.split_off(pos + 4);
            return Ok((buf, trailing));
        }
        if buf.len() >= MAX_HTTP_HEADER_BYTES {
            return Err(ProxyAbort::Failed);
        }
        let n = tokio::time::timeout(
            Duration::from_millis(IDLE_TIMEOUT_MS),
            client.read(&mut chunk),
        )
        .await
        .map_err(|_| ProxyAbort::Failed)?
        .map_err(|_| ProxyAbort::Failed)?;
        if n == 0 {
            return Err(ProxyAbort::Failed);
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_HTTP_HEADER_BYTES
            && buf.windows(4).position(|win| win == b"\r\n\r\n").is_none()
        {
            return Err(ProxyAbort::Failed);
        }
    }
}

async fn connect_target(
    target: &crate::webapp_proxy::ConnectTarget,
    config: &WebAppProxyConfig,
    ctx: &AcceptLoopContext,
) -> Result<TcpStream, ProxyAbort> {
    let ips = resolve_ips(
        &target.host,
        target.port,
        config,
        &ctx.dns_cache,
        &ctx.http_client,
    )
    .await?;
    for ip in ips {
        let addr = SocketAddr::new(ip, target.port);
        if let Ok(Ok(stream)) = tokio::time::timeout(
            Duration::from_millis(CONNECT_TIMEOUT_MS),
            TcpStream::connect(addr),
        )
        .await
        {
            let _ = stream.set_nodelay(true);
            return Ok(stream);
        }
    }
    Err(ProxyAbort::Failed)
}

async fn open_route_stream(
    target: &crate::webapp_proxy::ConnectTarget,
    route: &WebAppRoute,
    config: &WebAppProxyConfig,
    ctx: &AcceptLoopContext,
) -> Result<TcpStream, ProxyAbort> {
    match route {
        WebAppRoute::DirectPlain | WebAppRoute::DirectDpiBypass => {
            connect_target(target, config, ctx).await
        }
        WebAppRoute::UpstreamHttp { host, port } => {
            let proxy_target = crate::webapp_proxy::ConnectTarget {
                host: host.clone(),
                port: *port,
            };
            let mut stream = connect_target(&proxy_target, config, ctx).await?;
            let req = format!(
                "CONNECT {}:{} HTTP/1.1\r\nHost: {}:{}\r\n\r\n",
                target.host, target.port, target.host, target.port
            );
            stream
                .write_all(req.as_bytes())
                .await
                .map_err(|_| ProxyAbort::Failed)?;
            let (head, _rest) = read_http_head(&mut stream).await?;
            let first = core::str::from_utf8(&head)
                .map_err(|_| ProxyAbort::Failed)?
                .split("\r\n")
                .next()
                .unwrap_or("");
            if first.contains(" 200") {
                Ok(stream)
            } else {
                Err(ProxyAbort::Failed)
            }
        }
        WebAppRoute::UpstreamSocks5 { host, port } => {
            let proxy_target = crate::webapp_proxy::ConnectTarget {
                host: host.clone(),
                port: *port,
            };
            let mut stream = connect_target(&proxy_target, config, ctx).await?;
            socks5_connect(&mut stream, target, config).await?;
            Ok(stream)
        }
    }
}

async fn socks5_connect(
    stream: &mut TcpStream,
    target: &crate::webapp_proxy::ConnectTarget,
    config: &WebAppProxyConfig,
) -> Result<(), ProxyAbort> {
    let methods: &[u8] = if config.upstream_username.is_empty() {
        &[0x05, 0x01, 0x00]
    } else {
        &[0x05, 0x02, 0x00, 0x02]
    };
    stream
        .write_all(methods)
        .await
        .map_err(|_| ProxyAbort::Failed)?;
    let mut choice = [0_u8; 2];
    stream
        .read_exact(&mut choice)
        .await
        .map_err(|_| ProxyAbort::Failed)?;
    if choice[0] != 0x05 || choice[1] == 0xFF {
        return Err(ProxyAbort::Failed);
    }
    if choice[1] == 0x02 {
        let user = config.upstream_username.as_bytes();
        let pass = config.upstream_password.as_bytes();
        let ulen = u8::try_from(user.len()).map_err(|_| ProxyAbort::Failed)?;
        let plen = u8::try_from(pass.len()).map_err(|_| ProxyAbort::Failed)?;
        let mut auth = Vec::with_capacity(3 + user.len() + pass.len());
        auth.extend_from_slice(&[0x01, ulen]);
        auth.extend_from_slice(user);
        auth.push(plen);
        auth.extend_from_slice(pass);
        stream
            .write_all(&auth)
            .await
            .map_err(|_| ProxyAbort::Failed)?;
        let mut resp = [0_u8; 2];
        stream
            .read_exact(&mut resp)
            .await
            .map_err(|_| ProxyAbort::Failed)?;
        if resp[1] != 0x00 {
            return Err(ProxyAbort::Failed);
        }
    }
    let host_bytes = target.host.as_bytes();
    let hlen = u8::try_from(host_bytes.len()).map_err(|_| ProxyAbort::Failed)?;
    let mut req = Vec::with_capacity(7 + host_bytes.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, hlen]);
    req.extend_from_slice(host_bytes);
    req.extend_from_slice(&target.port.to_be_bytes());
    stream
        .write_all(&req)
        .await
        .map_err(|_| ProxyAbort::Failed)?;
    let mut header = [0_u8; 4];
    stream
        .read_exact(&mut header)
        .await
        .map_err(|_| ProxyAbort::Failed)?;
    if header[1] != 0x00 {
        return Err(ProxyAbort::Failed);
    }
    let skip_len = match header[3] {
        0x01 => 4,
        0x04 => 16,
        0x03 => {
            let mut len = [0_u8; 1];
            stream
                .read_exact(&mut len)
                .await
                .map_err(|_| ProxyAbort::Failed)?;
            usize::from(len[0])
        }
        _ => return Err(ProxyAbort::Failed),
    };
    let mut discard = vec![0_u8; skip_len + 2];
    stream
        .read_exact(&mut discard)
        .await
        .map_err(|_| ProxyAbort::Failed)?;
    Ok(())
}

async fn write_maybe_split(
    upstream: &mut TcpStream,
    data: &[u8],
    route: &WebAppRoute,
) -> Result<(), ProxyAbort> {
    if *route == WebAppRoute::DirectDpiBypass && should_split_tls_client_hello(data) {
        let (head, tail) = data.split_at(CLIENT_HELLO_SPLIT_OFFSET);
        upstream
            .write_all(head)
            .await
            .map_err(|_| ProxyAbort::Failed)?;
        upstream.flush().await.map_err(|_| ProxyAbort::Failed)?;
        tokio::time::sleep(Duration::from_millis(CLIENT_HELLO_SPLIT_DELAY_MS)).await;
        upstream
            .write_all(tail)
            .await
            .map_err(|_| ProxyAbort::Failed)?;
    } else {
        upstream
            .write_all(data)
            .await
            .map_err(|_| ProxyAbort::Failed)?;
    }
    upstream.flush().await.map_err(|_| ProxyAbort::Failed)?;
    Ok(())
}

async fn relay_streams(
    client: TcpStream,
    upstream: TcpStream,
    route: &WebAppRoute,
) -> Result<(), ProxyAbort> {
    let (mut cr, mut cw) = client.into_split();
    let (mut ur, mut uw) = upstream.into_split();
    let dpi_bypass = *route == WebAppRoute::DirectDpiBypass;

    let c2u = async move {
        let mut buf = vec![0_u8; 16 * 1024];
        let mut first_packet = true;
        loop {
            let n = tokio::time::timeout(Duration::from_millis(IDLE_TIMEOUT_MS), cr.read(&mut buf))
                .await
                .map_err(|_| ProxyAbort::Failed)?
                .map_err(|_| ProxyAbort::Failed)?;
            if n == 0 {
                let _ = uw.shutdown().await;
                break Ok::<(), ProxyAbort>(());
            }
            if first_packet && dpi_bypass && should_split_tls_client_hello(&buf[..n]) {
                let (head, tail) = buf[..n].split_at(CLIENT_HELLO_SPLIT_OFFSET);
                uw.write_all(head).await.map_err(|_| ProxyAbort::Failed)?;
                uw.flush().await.map_err(|_| ProxyAbort::Failed)?;
                tokio::time::sleep(Duration::from_millis(CLIENT_HELLO_SPLIT_DELAY_MS)).await;
                uw.write_all(tail).await.map_err(|_| ProxyAbort::Failed)?;
            } else {
                uw.write_all(&buf[..n])
                    .await
                    .map_err(|_| ProxyAbort::Failed)?;
            }
            first_packet = false;
        }
    };

    let u2c = async move {
        let mut buf = vec![0_u8; 16 * 1024];
        loop {
            let n = tokio::time::timeout(Duration::from_millis(IDLE_TIMEOUT_MS), ur.read(&mut buf))
                .await
                .map_err(|_| ProxyAbort::Failed)?
                .map_err(|_| ProxyAbort::Failed)?;
            if n == 0 {
                let _ = cw.shutdown().await;
                break Ok::<(), ProxyAbort>(());
            }
            cw.write_all(&buf[..n])
                .await
                .map_err(|_| ProxyAbort::Failed)?;
        }
    };

    let _ = tokio::try_join!(c2u, u2c);
    Ok(())
}
