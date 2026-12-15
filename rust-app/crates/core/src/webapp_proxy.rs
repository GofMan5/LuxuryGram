//! Local HTTP/`CONNECT` loopback proxy for Telegram Mini Apps (`WebApps`).
//!
//! Binds strictly to `127.0.0.1:<ephemeral>`, bounds active tunnels (`128`), caps HTTP headers
//! at `16 KiB`, refuses self-loop tunnels with `403 Forbidden`, optionally resolves hosts via
//! DNS-over-HTTPS (`512`-entry cache with `30s..=300s` TTL), and splits TLS `ClientHello` packets
//! across `2` bytes on direct DPI-bypass routes.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use luxurygram_domain::ToggleState;
use parking_lot::{Mutex, RwLock};
use tokio::net::TcpListener;
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinHandle;
use url::Url;

use crate::error::CoreError;
pub use crate::webapp_proxy_dns::DnsCache;
use crate::webapp_proxy_tunnel::{AcceptLoopContext, run_accept_loop};

/// Maximum concurrent active proxy tunnel sessions (`kMaxSessions`).
pub const MAX_WEBAPP_PROXY_SESSIONS: usize = 128;

/// Maximum HTTP request header size accepted from local `WebView` clients (`16 KiB`).
pub const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;

/// Outbound TCP connect timeout in milliseconds (`15s`).
pub const CONNECT_TIMEOUT_MS: u64 = 15_000;

/// Bidirectional relay idle timeout in milliseconds (`120s`).
pub const IDLE_TIMEOUT_MS: u64 = 120_000;

/// DNS-over-HTTPS query timeout in milliseconds (`4s`).
pub const DOH_TIMEOUT_MS: u64 = 4_000;

/// Delay in milliseconds inserted after splitting a TLS `ClientHello` record.
pub const CLIENT_HELLO_SPLIT_DELAY_MS: u64 = 1;

/// Byte offset where the initial TLS `ClientHello` record is split for DPI bypass.
pub const CLIENT_HELLO_SPLIT_OFFSET: usize = 2;

/// Minimum cached DNS TTL in seconds.
pub const MIN_DNS_TTL_SECS: u64 = 30;

/// Maximum cached DNS TTL in seconds.
pub const MAX_DNS_TTL_SECS: u64 = 300;

/// Maximum entries retained in the `WebApp` DoH/DNS cache.
pub const MAX_DNS_CACHE_ENTRIES: usize = 512;

/// Default Cloudflare DNS-over-HTTPS JSON endpoint.
pub const DEFAULT_DOH_ENDPOINT: &str = "https://1.1.1.1/dns-query";

/// Upstream proxy protocol configured for `WebApp` traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum UpstreamProxyMode {
    /// Direct connection without an upstream proxy.
    #[default]
    Direct,
    /// Upstream SOCKS5 proxy.
    Socks5,
    /// Upstream HTTP `CONNECT` proxy.
    Http,
}

/// Runtime configuration for [`WebAppLoopbackProxy`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebAppProxyConfig {
    /// Upstream proxy protocol or direct mode.
    pub upstream_mode: UpstreamProxyMode,
    /// Upstream proxy hostname or IP literal.
    pub upstream_host: String,
    /// Upstream proxy TCP port.
    pub upstream_port: u16,
    /// Optional upstream username.
    pub upstream_username: String,
    /// Optional upstream password.
    pub upstream_password: String,
    /// Whether TLS `ClientHello` splitting is enabled on direct routes.
    pub dpi_bypass: ToggleState,
    /// Whether DNS-over-HTTPS resolution is preferred over OS DNS.
    pub doh_enabled: ToggleState,
    /// JSON `DoH` endpoint URL (e.g. `https://1.1.1.1/dns-query`).
    pub doh_endpoint: String,
}

impl Default for WebAppProxyConfig {
    fn default() -> Self {
        Self {
            upstream_mode: UpstreamProxyMode::Direct,
            upstream_host: String::new(),
            upstream_port: 0,
            upstream_username: String::new(),
            upstream_password: String::new(),
            dpi_bypass: ToggleState::Enabled,
            doh_enabled: ToggleState::Disabled,
            doh_endpoint: DEFAULT_DOH_ENDPOINT.to_owned(),
        }
    }
}

/// Effective routing decision for a single `WebApp` proxy tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WebAppRoute {
    /// Forward through an upstream SOCKS5 server.
    UpstreamSocks5 {
        /// Upstream SOCKS5 host.
        host: String,
        /// Upstream SOCKS5 port.
        port: u16,
    },
    /// Forward through an upstream HTTP proxy server.
    UpstreamHttp {
        /// Upstream HTTP host.
        host: String,
        /// Upstream HTTP port.
        port: u16,
    },
    /// Connect directly and split the initial TLS `ClientHello` record.
    DirectDpiBypass,
    /// Connect directly without packet splitting.
    DirectPlain,
}

/// Selects the effective route matching `ChooseWebAppRoute` in C++.
#[must_use]
pub fn choose_webapp_route(config: &WebAppProxyConfig) -> WebAppRoute {
    let has_upstream = !config.upstream_host.trim().is_empty() && config.upstream_port > 0;
    if has_upstream {
        match config.upstream_mode {
            UpstreamProxyMode::Socks5 => {
                return WebAppRoute::UpstreamSocks5 {
                    host: config.upstream_host.trim().to_owned(),
                    port: config.upstream_port,
                };
            }
            UpstreamProxyMode::Http => {
                return WebAppRoute::UpstreamHttp {
                    host: config.upstream_host.trim().to_owned(),
                    port: config.upstream_port,
                };
            }
            UpstreamProxyMode::Direct => {}
        }
    }
    if config.dpi_bypass == ToggleState::Enabled {
        WebAppRoute::DirectDpiBypass
    } else {
        WebAppRoute::DirectPlain
    }
}

/// Parsed host and port from a `CONNECT` authority or forward HTTP URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectTarget {
    /// Target hostname or unbracketed IP address.
    pub host: String,
    /// Target TCP port (`1..=65535`).
    pub port: u16,
}

/// Parsed and sanitized non-`CONNECT` HTTP forward request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpForwardRequest {
    /// Destination host and port.
    pub target: ConnectTarget,
    /// Serialized HTTP request head with hop-by-hop proxy headers stripped.
    pub rewritten_head: Vec<u8>,
}

/// Parses an HTTP `CONNECT` authority (`host:port` or `[ipv6]:port`).
///
/// # Errors
///
/// Returns [`CoreError::Network`] if the authority lacks a host, bracket, or nonzero port.
pub fn parse_http_connect_target(authority: &str) -> Result<ConnectTarget, CoreError> {
    let trimmed = authority.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Network {
            service: "webapp_proxy",
            detail: "empty CONNECT target".to_owned(),
        });
    }
    let (host, port_str) = if let Some(rest) = trimmed.strip_prefix('[') {
        let close = rest.find(']').ok_or_else(|| CoreError::Network {
            service: "webapp_proxy",
            detail: "unclosed IPv6 bracket in CONNECT target".to_owned(),
        })?;
        let host = &rest[..close];
        let after = &rest[close + 1..];
        let port_str = after.strip_prefix(':').ok_or_else(|| CoreError::Network {
            service: "webapp_proxy",
            detail: "missing port after IPv6 host in CONNECT target".to_owned(),
        })?;
        (host, port_str)
    } else {
        let colon = trimmed.rfind(':').ok_or_else(|| CoreError::Network {
            service: "webapp_proxy",
            detail: "missing port in CONNECT target".to_owned(),
        })?;
        (&trimmed[..colon], &trimmed[colon + 1..])
    };
    let port: u16 = port_str.parse().map_err(|_| CoreError::Network {
        service: "webapp_proxy",
        detail: "invalid port in CONNECT target".to_owned(),
    })?;
    if host.is_empty() || port == 0 {
        return Err(CoreError::Network {
            service: "webapp_proxy",
            detail: "invalid host or zero port in CONNECT target".to_owned(),
        });
    }
    Ok(ConnectTarget {
        host: host.to_owned(),
        port,
    })
}

/// Parses an HTTP proxy request head, extracting the upstream target and stripping proxy headers.
///
/// # Errors
///
/// Returns [`CoreError::Network`] on non-UTF-8 heads, malformed lines, or non-absolute URLs.
pub fn parse_http_forward_request(raw_head: &[u8]) -> Result<HttpForwardRequest, CoreError> {
    let text = core::str::from_utf8(raw_head).map_err(|_| CoreError::Network {
        service: "webapp_proxy",
        detail: "non-UTF8 HTTP request header".to_owned(),
    })?;
    let mut lines = text.split("\r\n");
    let request_line = lines.next().ok_or_else(|| CoreError::Network {
        service: "webapp_proxy",
        detail: "missing HTTP request line".to_owned(),
    })?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("HTTP/1.1");
    if method.is_empty() || raw_target.is_empty() || parts.next().is_some() {
        return Err(CoreError::Network {
            service: "webapp_proxy",
            detail: "malformed HTTP request line".to_owned(),
        });
    }

    let parsed = Url::parse(raw_target).map_err(|_| CoreError::Network {
        service: "webapp_proxy",
        detail: "absolute HTTP URL required for forward proxy request".to_owned(),
    })?;
    let host = parsed
        .host_str()
        .ok_or_else(|| CoreError::Network {
            service: "webapp_proxy",
            detail: "missing host in forward URL".to_owned(),
        })?
        .trim_matches(['[', ']'])
        .to_owned();
    let port = parsed.port_or_known_default().unwrap_or(80);
    let mut origin_path = parsed.path().to_owned();
    if origin_path.is_empty() {
        origin_path.push('/');
    }
    if let Some(query) = parsed.query() {
        origin_path.push('?');
        origin_path.push_str(query);
    }

    let mut rewritten = String::with_capacity(text.len());
    rewritten.push_str(method);
    rewritten.push(' ');
    rewritten.push_str(&origin_path);
    rewritten.push(' ');
    rewritten.push_str(version);
    rewritten.push_str("\r\n");

    let mut has_host = false;
    for line in lines {
        if line.is_empty() {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("proxy-connection:") || lower.starts_with("proxy-authorization:") {
            continue;
        }
        if lower.starts_with("host:") {
            has_host = true;
        }
        rewritten.push_str(line);
        rewritten.push_str("\r\n");
    }
    if !has_host {
        rewritten.push_str("Host: ");
        rewritten.push_str(&host);
        rewritten.push_str("\r\n");
    }
    rewritten.push_str("\r\n");

    Ok(HttpForwardRequest {
        target: ConnectTarget { host, port },
        rewritten_head: rewritten.into_bytes(),
    })
}

/// Returns `true` when `host` names a loopback interface (`localhost`, `127.*`, `::1`).
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let clean = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    if clean == "localhost" || clean.ends_with(".localhost") || clean.starts_with("127.") {
        return true;
    }
    clean.parse::<IpAddr>().is_ok_and(|addr| addr.is_loopback())
}

/// Returns `true` when tunneling to `host:port` would connect back into our own proxy socket.
#[must_use]
pub fn is_self_tunnel(host: &str, port: u16, listen_port: u16) -> bool {
    port == listen_port && is_loopback_host(host)
}

/// Returns `true` when `data` begins with a TLS `ClientHello` record suitable for splitting.
#[must_use]
pub fn should_split_tls_client_hello(data: &[u8]) -> bool {
    data.len() >= 6 && data[0] == 0x16 && data[1] == 0x03 && data[5] == 0x01
}

/// Returns a hard-coded fallback IPv4 address for core Telegram domains when DNS is unreachable.
#[must_use]
pub fn builtin_fallback_ip(host: &str) -> Option<IpAddr> {
    let lower = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if lower == "web.telegram.org" || lower.ends_with(".web.telegram.org") {
        return Some(IpAddr::V4(Ipv4Addr::new(149, 154, 167, 220)));
    }
    if lower == "t.me"
        || lower.ends_with(".t.me")
        || lower == "telegram.me"
        || lower == "telegram.org"
        || lower.ends_with(".telegram.org")
    {
        return Some(IpAddr::V4(Ipv4Addr::new(149, 154, 167, 99)));
    }
    None
}

/// Loopback HTTP/`CONNECT` proxy server dedicated to Telegram Mini Apps.
#[derive(Debug)]
pub struct WebAppLoopbackProxy {
    listen_addr: SocketAddr,
    config: Arc<RwLock<WebAppProxyConfig>>,
    dns_cache: Arc<Mutex<DnsCache>>,
    http_client: reqwest::Client,
    session_sem: Arc<Semaphore>,
    active_sessions: Arc<AtomicUsize>,
    shutdown_flag: Arc<AtomicBool>,
    shutdown_notify: Arc<Notify>,
    accept_task: Mutex<Option<JoinHandle<()>>>,
}

impl WebAppLoopbackProxy {
    /// Binds `127.0.0.1:0` and spawns the accept loop on the current Tokio runtime.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Io`] if binding the loopback listener fails.
    pub async fn start(config: WebAppProxyConfig) -> Result<Self, CoreError> {
        crate::runtime::ensure_rustls_provider();
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?;
        let listen_addr = listener.local_addr()?;
        let shared_config = Arc::new(RwLock::new(config));
        let dns_cache = Arc::new(Mutex::new(DnsCache::default()));
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_millis(DOH_TIMEOUT_MS))
            .build()
            .unwrap_or_default();
        let session_sem = Arc::new(Semaphore::new(MAX_WEBAPP_PROXY_SESSIONS));
        let active_sessions = Arc::new(AtomicUsize::new(0));
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let shutdown_notify = Arc::new(Notify::new());

        let loop_ctx = AcceptLoopContext {
            listen_port: listen_addr.port(),
            config: Arc::clone(&shared_config),
            dns_cache: Arc::clone(&dns_cache),
            http_client: http_client.clone(),
            session_sem: Arc::clone(&session_sem),
            active_sessions: Arc::clone(&active_sessions),
            shutdown_flag: Arc::clone(&shutdown_flag),
            shutdown_notify: Arc::clone(&shutdown_notify),
        };
        let accept_task = tokio::spawn(run_accept_loop(listener, loop_ctx));

        Ok(Self {
            listen_addr,
            config: shared_config,
            dns_cache,
            http_client,
            session_sem,
            active_sessions,
            shutdown_flag,
            shutdown_notify,
            accept_task: Mutex::new(Some(accept_task)),
        })
    }

    /// Binds and starts the proxy using an explicit Tokio runtime handle.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Io`] if binding the loopback listener fails.
    pub fn start_on(
        handle: &tokio::runtime::Handle,
        config: WebAppProxyConfig,
    ) -> Result<Self, CoreError> {
        handle.block_on(Self::start(config))
    }

    /// Returns the bound `127.0.0.1:<port>` socket address.
    #[must_use]
    pub const fn listen_addr(&self) -> SocketAddr {
        self.listen_addr
    }

    /// Returns the bound ephemeral TCP port.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.listen_addr.port()
    }

    /// Returns the loopback HTTP proxy URL string for `WebView` configuration.
    #[must_use]
    pub fn proxy_url(&self) -> String {
        format!("http://{}", self.listen_addr)
    }

    /// Returns the number of currently active proxy tunnel sessions.
    #[must_use]
    pub fn active_sessions(&self) -> usize {
        self.active_sessions.load(Ordering::Acquire)
    }

    /// Replaces the live proxy configuration without restarting the listener socket.
    pub fn update_config(&self, config: WebAppProxyConfig) {
        *self.config.write() = config;
    }

    /// Clears all cached DoH/DNS entries.
    pub fn clear_dns_cache(&self) {
        *self.dns_cache.lock() = DnsCache::default();
    }

    /// Exposes a copy of the active configuration.
    #[must_use]
    pub fn config_snapshot(&self) -> WebAppProxyConfig {
        self.config.read().clone()
    }

    /// Returns the number of currently cached DNS entries.
    #[must_use]
    pub fn cached_dns_len(&self) -> usize {
        self.dns_cache.lock().len()
    }

    /// Signals shutdown and aborts the accept loop cleanly.
    pub fn shutdown(&self) {
        self.shutdown_flag.store(true, Ordering::Release);
        self.shutdown_notify.notify_waiters();
        if let Some(handle) = self.accept_task.lock().take() {
            handle.abort();
        }
    }

    /// Returns available session permit count.
    #[must_use]
    pub fn available_session_permits(&self) -> usize {
        self.session_sem.available_permits()
    }

    /// Returns a reference to the HTTP client used for `DoH` queries.
    #[must_use]
    pub fn doh_client(&self) -> &reqwest::Client {
        &self.http_client
    }
}

impl Drop for WebAppLoopbackProxy {
    fn drop(&mut self) {
        self.shutdown();
    }
}
