//! Pure-Rust `VMess` / `VLESS` URI parsing, validation, and local loopback SOCKS5/HTTP bridge.
//!
//! Enforces `#![forbid(unsafe_code)]`, redacts UUIDs and full URIs in `Debug` output, and runs a
//! local loopback TCP listener (`127.0.0.1:0`) accepting both SOCKS5 (`0x05`) and HTTP `CONNECT`
//! handshakes to forward connections upstream via `VLESS` TCP framing or a configured local core
//! (`LUXURY_XRAY_SOCKS`).

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use compact_str::CompactString;
use luxurygram_domain::ProxyConfig;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tracing::{debug, warn};
use url::Url;

use crate::MtprotoError;

/// Parsed `vmess://` endpoint extracted from base64-encoded JSON (`v2rayN` / `Xray` format).
#[derive(Clone, PartialEq, Eq)]
pub struct VmessEndpoint {
    /// Original URI (never printed in `Debug`).
    pub uri: String,
    /// Upstream server hostname or IP literal.
    pub host: CompactString,
    /// Upstream server TCP port.
    pub port: u16,
    /// Client `UUIDv4` (redacted in `Debug`).
    pub uuid: String,
    /// `AlterID` (`0` for AEAD).
    pub alter_id: u16,
    /// Transport network (`tcp`, `ws`, `grpc`, `httpupgrade`).
    pub network: CompactString,
    /// Optional TLS setting (`tls`, `reality`, or empty).
    pub tls: CompactString,
    /// Optional TLS SNI override.
    pub sni: Option<CompactString>,
    /// Optional WebSocket/HTTP Host header.
    pub ws_host: Option<CompactString>,
    /// Optional WebSocket/HTTP path.
    pub path: Option<CompactString>,
    /// Optional human-readable profile remark (`ps`).
    pub remark: Option<CompactString>,
}

impl fmt::Debug for VmessEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VmessEndpoint")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("uuid", &"<redacted>")
            .field("uri", &"<redacted>")
            .field("alter_id", &self.alter_id)
            .field("network", &self.network)
            .field("tls", &self.tls)
            .field("sni", &self.sni)
            .field("ws_host", &self.ws_host)
            .field("path", &self.path)
            .field("remark", &self.remark)
            .finish()
    }
}

/// Parsed `vless://uuid@host:port?...` endpoint extracted from Xray share URL.
#[derive(Clone, PartialEq, Eq)]
pub struct VlessEndpoint {
    /// Original URI (never printed in `Debug`).
    pub uri: String,
    /// Upstream server hostname or IP literal.
    pub host: CompactString,
    /// Upstream server TCP port.
    pub port: u16,
    /// Client `UUIDv4` (redacted in `Debug`).
    pub uuid: String,
    /// Transport type (`tcp`, `ws`, `grpc`, `xhttp`).
    pub network: CompactString,
    /// Security layer (`none`, `tls`, `reality`).
    pub security: CompactString,
    /// Optional SNI override.
    pub sni: Option<CompactString>,
    /// Optional Host header / WebSocket host.
    pub ws_host: Option<CompactString>,
    /// Optional path / serviceName.
    pub path: Option<CompactString>,
    /// Optional flow control (e.g., `xtls-rprx-vision`).
    pub flow: Option<CompactString>,
    /// Optional URL fragment remark.
    pub remark: Option<CompactString>,
}

impl fmt::Debug for VlessEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VlessEndpoint")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("uuid", &"<redacted>")
            .field("uri", &"<redacted>")
            .field("network", &self.network)
            .field("security", &self.security)
            .field("sni", &self.sni)
            .field("ws_host", &self.ws_host)
            .field("path", &self.path)
            .field("flow", &self.flow)
            .field("remark", &self.remark)
            .finish()
    }
}

#[derive(Debug, Deserialize)]
struct RawVmessJson {
    #[serde(default)]
    ps: Option<String>,
    #[serde(default)]
    add: Option<String>,
    #[serde(default)]
    port: Option<serde_json::Value>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    aid: Option<serde_json::Value>,
    #[serde(default)]
    net: Option<String>,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    tls: Option<String>,
    #[serde(default)]
    sni: Option<String>,
}

/// Parses and validates a `vmess://<base64-json>` share URI.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if the scheme, base64 encoding, JSON schema, host, port,
/// or UUID is invalid.
pub fn parse_vmess_uri(uri: &str) -> Result<VmessEndpoint, MtprotoError> {
    let trimmed = uri.trim();
    let payload = trimmed
        .strip_prefix("vmess://")
        .ok_or(MtprotoError::InvalidProxy {
            reason: "vmess URI must start with vmess://",
        })?;
    let payload_no_fragment = payload.split('#').next().unwrap_or(payload).trim();
    let decoded = decode_base64_flexible(payload_no_fragment)?;
    let parsed: RawVmessJson =
        serde_json::from_slice(&decoded).map_err(|_| MtprotoError::InvalidProxy {
            reason: "vmess base64 payload must decode to valid JSON object",
        })?;

    let host = parsed
        .add
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty() && !h.contains(char::is_whitespace))
        .ok_or(MtprotoError::InvalidProxy {
            reason: "vmess JSON missing valid server address (`add`)",
        })?;
    let port = parse_json_port(parsed.port.as_ref())?;
    let uuid = parsed
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| parse_uuid_bytes(id).is_ok())
        .ok_or(MtprotoError::InvalidProxy {
            reason: "vmess JSON missing valid UUID (`id`)",
        })?;
    let alter_id = parse_json_u16(parsed.aid.as_ref()).unwrap_or(0);
    let network = non_empty_trimmed(parsed.net.as_deref()).unwrap_or("tcp");

    Ok(VmessEndpoint {
        uri: trimmed.to_owned(),
        host: CompactString::from(host),
        port,
        uuid: uuid.to_owned(),
        alter_id,
        network: CompactString::from(network),
        tls: CompactString::from(non_empty_trimmed(parsed.tls.as_deref()).unwrap_or("")),
        sni: non_empty_trimmed(parsed.sni.as_deref()).map(CompactString::from),
        ws_host: non_empty_trimmed(parsed.host.as_deref()).map(CompactString::from),
        path: non_empty_trimmed(parsed.path.as_deref()).map(CompactString::from),
        remark: non_empty_trimmed(parsed.ps.as_deref()).map(CompactString::from),
    })
}

/// Parses and validates a `vless://uuid@host:port?...` share URI.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if the scheme, URL, host, port, or UUID is malformed.
pub fn parse_vless_uri(uri: &str) -> Result<VlessEndpoint, MtprotoError> {
    let trimmed = uri.trim();
    if !trimmed.starts_with("vless://") {
        return Err(MtprotoError::InvalidProxy {
            reason: "vless URI must start with vless://",
        });
    }
    let parsed = Url::parse(trimmed).map_err(|_| MtprotoError::InvalidProxy {
        reason: "malformed vless URL",
    })?;
    let uuid = parsed.username().trim();
    let _ = parse_uuid_bytes(uuid)?;
    let host = parsed
        .host_str()
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .ok_or(MtprotoError::InvalidProxy {
            reason: "vless URL missing server host",
        })?;
    let port = parsed.port().ok_or(MtprotoError::InvalidProxy {
        reason: "vless URL missing server port",
    })?;

    let mut network = CompactString::const_new("tcp");
    let mut security = CompactString::const_new("none");
    let mut sni = None;
    let mut ws_host = None;
    let mut path = None;
    let mut flow = None;

    for (key, value) in parsed.query_pairs() {
        let val = value.trim();
        if val.is_empty() {
            continue;
        }
        match key.as_ref() {
            "type" => network = CompactString::from(val),
            "security" => security = CompactString::from(val),
            "sni" => sni = Some(CompactString::from(val)),
            "host" => ws_host = Some(CompactString::from(val)),
            "path" | "serviceName" => path = Some(CompactString::from(val)),
            "flow" => flow = Some(CompactString::from(val)),
            _ => {}
        }
    }

    Ok(VlessEndpoint {
        uri: trimmed.to_owned(),
        host: CompactString::from(host.trim_matches(['[', ']'])),
        port,
        uuid: uuid.to_owned(),
        network,
        security,
        sni,
        ws_host,
        path,
        flow,
        remark: parsed
            .fragment()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(CompactString::from),
    })
}

/// Validates a domain [`ProxyConfig::Vmess`] or [`ProxyConfig::Vless`] variant.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if URI parsing fails or declared host/port mismatches
/// the parsed endpoint.
pub fn validate_xray_proxy(proxy: &ProxyConfig) -> Result<(), MtprotoError> {
    match proxy {
        ProxyConfig::Vmess { uri, host, port } => {
            let parsed = parse_vmess_uri(uri)?;
            if !host.trim().is_empty() && parsed.host.as_str() != host.trim() {
                return Err(MtprotoError::InvalidProxy {
                    reason: "vmess host field disagrees with decoded URI",
                });
            }
            if *port != 0 && parsed.port != *port {
                return Err(MtprotoError::InvalidProxy {
                    reason: "vmess port field disagrees with decoded URI",
                });
            }
            Ok(())
        }
        ProxyConfig::Vless { uri, host, port } => {
            let parsed = parse_vless_uri(uri)?;
            if !host.trim().is_empty() && parsed.host.as_str() != host.trim() {
                return Err(MtprotoError::InvalidProxy {
                    reason: "vless host field disagrees with decoded URI",
                });
            }
            if *port != 0 && parsed.port != *port {
                return Err(MtprotoError::InvalidProxy {
                    reason: "vless port field disagrees with decoded URI",
                });
            }
            Ok(())
        }
        _ => Err(MtprotoError::InvalidProxy {
            reason: "expected Vmess or Vless proxy configuration",
        }),
    }
}

/// Upstream forwarding mode executed by [`LoopbackBridgeHandle`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BridgeUpstream {
    /// Relay through a running local/external SOCKS5 forwarder (e.g., Xray core at `127.0.0.1:10808`).
    Socks5(SocketAddr),
    /// Native pure-Rust VLESS v0 TCP header relay (`version(0) + UUID(16) + addons(0) + cmd(1) + dest`).
    VlessTcp {
        /// Remote VLESS server host.
        host: CompactString,
        /// Remote VLESS server TCP port.
        port: u16,
        /// Validated 16-byte user UUID.
        uuid_bytes: [u8; 16],
    },
    /// Raw direct TCP forwarder useful for loopback unit tests and local gateway chaining.
    DirectTcp {
        /// Upstream host.
        host: CompactString,
        /// Upstream port.
        port: u16,
    },
}

/// Handle to a running local loopback SOCKS5 + HTTP `CONNECT` proxy listener (`127.0.0.1:<port>`).
pub struct LoopbackBridgeHandle {
    local_addr: SocketAddr,
    upstream: BridgeUpstream,
    shutdown: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

impl fmt::Debug for LoopbackBridgeHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoopbackBridgeHandle")
            .field("local_addr", &self.local_addr)
            .field("upstream_kind", &upstream_kind(&self.upstream))
            .finish_non_exhaustive()
    }
}

impl Drop for LoopbackBridgeHandle {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        self.task.abort();
    }
}

impl LoopbackBridgeHandle {
    /// Returns the local `127.0.0.1:<port>` listener socket address.
    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Returns a `socks5://127.0.0.1:<port>` URI ready for `grammers` `ConnectionParams`.
    pub fn socks5_url(&self) -> String {
        format!("socks5://{}", self.local_addr)
    }

    /// Returns an `http://127.0.0.1:<port>` URI for HTTP `CONNECT` clients.
    pub fn http_connect_url(&self) -> String {
        format!("http://{}", self.local_addr)
    }
}

const fn upstream_kind(upstream: &BridgeUpstream) -> &'static str {
    match upstream {
        BridgeUpstream::Socks5(_) => "socks5",
        BridgeUpstream::VlessTcp { .. } => "vless-tcp",
        BridgeUpstream::DirectTcp { .. } => "direct-tcp",
    }
}

/// Resolves the active forwarding upstream strategy for [`ProxyConfig::Vmess`] or [`ProxyConfig::Vless`].
///
/// Checks `LUXURY_XRAY_SOCKS` (`host:port`) first so external Xray/Sing-box cores handle TLS/Reality/AEAD,
/// and falls back to native pure-Rust `VLESS` v0 TCP framing (`security=none`) or direct TCP forwarding.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if `proxy` is malformed or not `Vmess`/`Vless`.
pub fn resolve_bridge_upstream(proxy: &ProxyConfig) -> Result<BridgeUpstream, MtprotoError> {
    validate_xray_proxy(proxy)?;
    if let Ok(raw) = std::env::var("LUXURY_XRAY_SOCKS")
        && let Ok(addr) = raw.trim().parse::<SocketAddr>()
    {
        return Ok(BridgeUpstream::Socks5(addr));
    }
    match proxy {
        ProxyConfig::Vless { uri, .. } => {
            let parsed = parse_vless_uri(uri)?;
            let uuid_bytes = parse_uuid_bytes(&parsed.uuid)?;
            if parsed.security.eq_ignore_ascii_case("none")
                && parsed.network.eq_ignore_ascii_case("tcp")
            {
                Ok(BridgeUpstream::VlessTcp {
                    host: parsed.host,
                    port: parsed.port,
                    uuid_bytes,
                })
            } else {
                Ok(BridgeUpstream::DirectTcp {
                    host: parsed.host,
                    port: parsed.port,
                })
            }
        }
        ProxyConfig::Vmess { uri, .. } => {
            let parsed = parse_vmess_uri(uri)?;
            Ok(BridgeUpstream::DirectTcp {
                host: parsed.host,
                port: parsed.port,
            })
        }
        _ => Err(MtprotoError::InvalidProxy {
            reason: "expected Vmess or Vless proxy configuration",
        }),
    }
}

/// Starts an asynchronous local loopback SOCKS5 + HTTP `CONNECT` bridge forwarding to `upstream`.
///
/// # Errors
///
/// Returns [`MtprotoError::Io`] if binding `127.0.0.1:0` fails.
pub async fn start_loopback_proxy_bridge(
    upstream: BridgeUpstream,
) -> Result<LoopbackBridgeHandle, MtprotoError> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let local_addr = listener.local_addr()?;
    let shutdown = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&shutdown);
    let shared_upstream = Arc::new(upstream.clone());

    let task = tokio::spawn(async move {
        while !flag.load(Ordering::Acquire) {
            match listener.accept().await {
                Ok((stream, _peer)) => {
                    let up = Arc::clone(&shared_upstream);
                    tokio::spawn(async move {
                        if let Err(err) = handle_loopback_client(stream, &up).await {
                            debug!(%err, "loopback proxy connection closed");
                        }
                    });
                }
                Err(err) => {
                    warn!(%err, "loopback proxy accept failed");
                    break;
                }
            }
        }
    });

    Ok(LoopbackBridgeHandle {
        local_addr,
        upstream,
        shutdown,
        task,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TargetAddress {
    Ip(IpAddr),
    Domain(String),
}

async fn handle_loopback_client(
    mut client: TcpStream,
    upstream: &BridgeUpstream,
) -> Result<(), MtprotoError> {
    let mut first = [0_u8; 1];
    client.read_exact(&mut first).await?;
    let (target_addr, target_port) = if first[0] == 0x05 {
        negotiate_loopback_socks5(&mut client).await?
    } else {
        negotiate_loopback_http_connect(&mut client, first[0]).await?
    };

    let mut remote = match upstream {
        BridgeUpstream::Socks5(socks_addr) => {
            let mut s = TcpStream::connect(*socks_addr).await?;
            socks5_client_connect(&mut s, &target_addr, target_port).await?;
            s
        }
        BridgeUpstream::VlessTcp {
            host,
            port,
            uuid_bytes,
        } => {
            let mut s = TcpStream::connect((host.as_str(), *port)).await?;
            let header = build_vless_tcp_request(uuid_bytes, &target_addr, target_port)?;
            s.write_all(&header).await?;
            s.flush().await?;
            let mut ack = [0_u8; 2];
            s.read_exact(&mut ack).await?;
            if ack[0] != 0x00 {
                return Err(MtprotoError::InvalidProxy {
                    reason: "unsupported VLESS response header version",
                });
            }
            if ack[1] > 0 {
                let mut skip = vec![0_u8; usize::from(ack[1])];
                s.read_exact(&mut skip).await?;
            }
            s
        }
        BridgeUpstream::DirectTcp { host, port } => {
            TcpStream::connect((host.as_str(), *port)).await?
        }
    };

    let _ = tokio::io::copy_bidirectional(&mut client, &mut remote).await;
    Ok(())
}

async fn negotiate_loopback_socks5(
    client: &mut TcpStream,
) -> Result<(TargetAddress, u16), MtprotoError> {
    let mut len_buf = [0_u8; 1];
    client.read_exact(&mut len_buf).await?;
    let n_methods = usize::from(len_buf[0]);
    let mut methods = vec![0_u8; n_methods];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&0x00) {
        let _ = client.write_all(&[0x05, 0xFF]).await;
        return Err(MtprotoError::Socks5(
            "loopback SOCKS5 requires NO AUTH (0x00)".to_owned(),
        ));
    }
    client.write_all(&[0x05, 0x00]).await?;

    let mut hdr = [0_u8; 4];
    client.read_exact(&mut hdr).await?;
    if hdr[0] != 0x05 || hdr[1] != 0x01 {
        return Err(MtprotoError::Socks5(
            "loopback SOCKS5 only supports CONNECT (0x01)".to_owned(),
        ));
    }
    let addr = match hdr[3] {
        0x01 => {
            let mut ip = [0_u8; 4];
            client.read_exact(&mut ip).await?;
            TargetAddress::Ip(IpAddr::V4(Ipv4Addr::from(ip)))
        }
        0x03 => {
            let mut dlen = [0_u8; 1];
            client.read_exact(&mut dlen).await?;
            let mut raw = vec![0_u8; usize::from(dlen[0])];
            client.read_exact(&mut raw).await?;
            let host = String::from_utf8(raw)
                .map_err(|_| MtprotoError::Socks5("invalid UTF-8 domain in SOCKS5".to_owned()))?;
            TargetAddress::Domain(host)
        }
        0x04 => {
            let mut ip = [0_u8; 16];
            client.read_exact(&mut ip).await?;
            TargetAddress::Ip(IpAddr::V6(Ipv6Addr::from(ip)))
        }
        _ => {
            return Err(MtprotoError::Socks5(
                "unsupported SOCKS5 address type".to_owned(),
            ));
        }
    };
    let mut port_buf = [0_u8; 2];
    client.read_exact(&mut port_buf).await?;
    let port = u16::from_be_bytes(port_buf);
    client
        .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
        .await?;
    Ok((addr, port))
}

async fn negotiate_loopback_http_connect(
    client: &mut TcpStream,
    first_byte: u8,
) -> Result<(TargetAddress, u16), MtprotoError> {
    let mut head = vec![first_byte];
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 8_192 {
        let n = client.read(&mut byte).await?;
        if n == 0 {
            break;
        }
        head.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&head);
    let first_line = text.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let authority = parts.next().unwrap_or("");
    if !method.eq_ignore_ascii_case("CONNECT") || authority.is_empty() {
        return Err(MtprotoError::InvalidProxy {
            reason: "loopback HTTP bridge only supports CONNECT requests",
        });
    }
    let (host_str, port_str) = authority
        .rsplit_once(':')
        .ok_or(MtprotoError::InvalidProxy {
            reason: "HTTP CONNECT authority missing :port",
        })?;
    let port: u16 = port_str.parse().map_err(|_| MtprotoError::InvalidProxy {
        reason: "invalid HTTP CONNECT port",
    })?;
    let clean_host = host_str.trim_matches(['[', ']']);
    let addr = match clean_host.parse::<IpAddr>() {
        Ok(ip) => TargetAddress::Ip(ip),
        Err(_) => TargetAddress::Domain(clean_host.to_owned()),
    };
    client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;
    Ok((addr, port))
}

async fn socks5_client_connect(
    stream: &mut TcpStream,
    target: &TargetAddress,
    port: u16,
) -> Result<(), MtprotoError> {
    stream.write_all(&[0x05, 0x01, 0x00]).await?;
    let mut auth_resp = [0_u8; 2];
    stream.read_exact(&mut auth_resp).await?;
    if auth_resp != [0x05, 0x00] {
        return Err(MtprotoError::Socks5(
            "upstream SOCKS5 rejected NO AUTH".to_owned(),
        ));
    }
    let mut req = vec![0x05, 0x01, 0x00];
    match target {
        TargetAddress::Ip(IpAddr::V4(v4)) => {
            req.push(0x01);
            req.extend_from_slice(&v4.octets());
        }
        TargetAddress::Ip(IpAddr::V6(v6)) => {
            req.push(0x04);
            req.extend_from_slice(&v6.octets());
        }
        TargetAddress::Domain(dom) => {
            let len = u8::try_from(dom.len())
                .map_err(|_| MtprotoError::Socks5("domain exceeds 255 bytes".to_owned()))?;
            req.push(0x03);
            req.push(len);
            req.extend_from_slice(dom.as_bytes());
        }
    }
    req.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&req).await?;
    let mut rep = [0_u8; 4];
    stream.read_exact(&mut rep).await?;
    if rep[1] != 0x00 {
        return Err(MtprotoError::Socks5(format!(
            "upstream SOCKS5 CONNECT failed with code {}",
            rep[1]
        )));
    }
    let skip_len = match rep[3] {
        0x01 => 4 + 2,
        0x04 => 16 + 2,
        0x03 => {
            let mut l = [0_u8; 1];
            stream.read_exact(&mut l).await?;
            usize::from(l[0]) + 2
        }
        _ => {
            return Err(MtprotoError::Socks5(
                "invalid ATYP in upstream SOCKS5 reply".to_owned(),
            ));
        }
    };
    let mut sink = vec![0_u8; skip_len];
    stream.read_exact(&mut sink).await?;
    Ok(())
}

/// Encodes a standard `VLESS` v0 TCP handshake request header.
///
/// Format: `version(0x00) || uuid(16B) || addon_len(0x00) || cmd(0x01) || port_be(2B) || atyp || addr`.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if a target domain exceeds `255` bytes.
fn build_vless_tcp_request(
    uuid_bytes: &[u8; 16],
    target: &TargetAddress,
    port: u16,
) -> Result<Vec<u8>, MtprotoError> {
    let mut out = Vec::with_capacity(64);
    out.push(0x00);
    out.extend_from_slice(uuid_bytes);
    out.push(0x00);
    out.push(0x01);
    out.extend_from_slice(&port.to_be_bytes());
    match target {
        TargetAddress::Ip(IpAddr::V4(v4)) => {
            out.push(0x01);
            out.extend_from_slice(&v4.octets());
        }
        TargetAddress::Domain(dom) => {
            let len = u8::try_from(dom.len()).map_err(|_| MtprotoError::InvalidProxy {
                reason: "VLESS target domain exceeds 255 bytes",
            })?;
            out.push(0x02);
            out.push(len);
            out.extend_from_slice(dom.as_bytes());
        }
        TargetAddress::Ip(IpAddr::V6(v6)) => {
            out.push(0x03);
            out.extend_from_slice(&v6.octets());
        }
    }
    Ok(out)
}

fn non_empty_trimmed(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

fn parse_json_u16(val: Option<&serde_json::Value>) -> Option<u16> {
    match val? {
        serde_json::Value::Number(num) => num.as_u64().and_then(|v| u16::try_from(v).ok()),
        serde_json::Value::String(s) => s.trim().parse::<u16>().ok(),
        _ => None,
    }
}

fn parse_json_port(val: Option<&serde_json::Value>) -> Result<u16, MtprotoError> {
    parse_json_u16(val)
        .filter(|&p| p > 0)
        .ok_or(MtprotoError::InvalidProxy {
            reason: "vmess JSON port must be in range 1..=65535",
        })
}

fn parse_uuid_bytes(raw: &str) -> Result<[u8; 16], MtprotoError> {
    let hex_only: String = raw.chars().filter(|&c| c != '-').collect();
    if hex_only.len() != 32 || !hex_only.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(MtprotoError::InvalidProxy {
            reason: "UUID must be 32 hex characters (with optional hyphens)",
        });
    }
    let mut bytes = [0_u8; 16];
    for (idx, chunk) in hex_only.as_bytes().chunks_exact(2).enumerate() {
        let s = std::str::from_utf8(chunk).map_err(|_| MtprotoError::InvalidProxy {
            reason: "UUID must be valid ASCII hex",
        })?;
        bytes[idx] = u8::from_str_radix(s, 16).map_err(|_| MtprotoError::InvalidProxy {
            reason: "UUID contains non-hex nibble",
        })?;
    }
    Ok(bytes)
}

fn decode_base64_flexible(input: &str) -> Result<Vec<u8>, MtprotoError> {
    let clean: String = input
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '=')
        .collect();
    if clean.is_empty() || clean.len() % 4 == 1 {
        return Err(MtprotoError::InvalidProxy {
            reason: "invalid base64 vmess payload length",
        });
    }
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut buf = 0_u32;
    let mut bits = 0_u32;
    for byte in clean.bytes() {
        let val = match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'a'..=b'z' => u32::from(byte - b'a' + 26),
            b'0'..=b'9' => u32::from(byte - b'0' + 52),
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => {
                return Err(MtprotoError::InvalidProxy {
                    reason: "invalid character in base64 vmess payload",
                });
            }
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF).to_be_bytes()[3]);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_b64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
            let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
            let t = (b0 << 16) | (b1 << 8) | b2;
            out.push(char::from(
                ALPHABET[usize::try_from((t >> 18) & 0x3F).unwrap_or(0)],
            ));
            out.push(char::from(
                ALPHABET[usize::try_from((t >> 12) & 0x3F).unwrap_or(0)],
            ));
            if chunk.len() > 1 {
                out.push(char::from(
                    ALPHABET[usize::try_from((t >> 6) & 0x3F).unwrap_or(0)],
                ));
            }
            if chunk.len() > 2 {
                out.push(char::from(ALPHABET[usize::try_from(t & 0x3F).unwrap_or(0)]));
            }
        }
        out
    }

    #[test]
    fn parses_vmess_and_vless_uris_and_redacts_uuid_in_debug() {
        let json = r#"{"v":"2","ps":"Frankfurt","add":"edge.example.org","port":"443","id":"11111111-2222-3333-4444-555555555555","aid":0,"net":"ws","host":"cdn.example.org","path":"/tg","tls":"tls","sni":"edge.example.org"}"#;
        let vmess_uri = format!("vmess://{}", encode_b64(json.as_bytes()));
        let parsed_vmess = parse_vmess_uri(&vmess_uri).expect("valid vmess URI");
        assert_eq!(parsed_vmess.host, "edge.example.org", "host must match");
        assert_eq!(parsed_vmess.port, 443, "port must match");
        assert_eq!(parsed_vmess.network, "ws", "network must match");
        let dbg_vmess = format!("{parsed_vmess:?}");
        assert!(
            !dbg_vmess.contains("11111111-2222"),
            "Debug must redact vmess UUID"
        );
        assert!(
            dbg_vmess.contains("<redacted>"),
            "Debug must show redaction marker"
        );

        let link = "vless://aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee@198.51.100.10:8443?type=tcp&security=none&sni=example.com#NodeOne";
        let decoded = parse_vless_uri(link).expect("valid vless URI");
        assert_eq!(decoded.host, "198.51.100.10", "vless host must match");
        assert_eq!(decoded.port, 8443, "vless port must match");
        let redacted_text = format!("{decoded:?}");
        assert!(
            !redacted_text.contains("aaaaaaaa-bbbb"),
            "Debug must redact vless UUID"
        );
    }

    #[tokio::test]
    async fn loopback_bridge_forwards_socks5_and_http_connect_with_vless_header() {
        let upstream_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bind mock vless upstream");
        let upstream_addr = upstream_listener.local_addr().expect("upstream addr");

        let uuid_str = "00112233-4455-6677-8899-aabbccddeeff";
        let expected_uuid = parse_uuid_bytes(uuid_str).expect("uuid bytes");

        let server_task = tokio::spawn(async move {
            let (mut sock, _) = upstream_listener.accept().await.expect("accept vless");
            let mut header = [0_u8; 26];
            sock.read_exact(&mut header).await.expect("read vless hdr");
            assert_eq!(header[0], 0x00, "VLESS version must be 0");
            assert_eq!(&header[1..17], &expected_uuid, "VLESS UUID must match");
            assert_eq!(header[18], 0x01, "VLESS cmd must be TCP CONNECT");
            assert_eq!(header[21], 0x01, "VLESS ATYP must be IPv4");
            sock.write_all(&[0x00, 0x00]).await.expect("write ack");
            let mut ping = [0_u8; 4];
            sock.read_exact(&mut ping).await.expect("read ping");
            assert_eq!(&ping, b"PING", "payload must forward transparently");
            sock.write_all(b"PONG").await.expect("write pong");
        });

        let bridge = start_loopback_proxy_bridge(BridgeUpstream::VlessTcp {
            host: CompactString::from(upstream_addr.ip().to_string()),
            port: upstream_addr.port(),
            uuid_bytes: expected_uuid,
        })
        .await
        .expect("start loopback bridge");

        let mut client = TcpStream::connect(bridge.local_addr())
            .await
            .expect("connect loopback");
        client
            .write_all(&[0x05, 0x01, 0x00])
            .await
            .expect("socks5 greeting");
        let mut auth = [0_u8; 2];
        client.read_exact(&mut auth).await.expect("socks5 auth");
        assert_eq!(auth, [0x05, 0x00], "socks5 NO AUTH must succeed");
        client
            .write_all(&[0x05, 0x01, 0x00, 0x01, 149, 154, 167, 50, 0x01, 0xBB])
            .await
            .expect("socks5 connect");
        let mut reply = [0_u8; 10];
        client.read_exact(&mut reply).await.expect("socks5 reply");
        assert_eq!(reply[1], 0x00, "socks5 CONNECT reply must be ok");

        client.write_all(b"PING").await.expect("send ping");
        let mut pong = [0_u8; 4];
        client.read_exact(&mut pong).await.expect("read pong");
        assert_eq!(&pong, b"PONG", "roundtrip pong must succeed");
        server_task.await.expect("mock server clean exit");
    }
}
