//! Built-in WebSocket `MTProto` transport (`wss://kws{1..5|203}[-1].web.telegram.org/apiws`).
//!
//! Mirrors the state machine, endpoint mapping, RFC 6455 binary framing, ping/pong liveness,
//! route memory, stall/refused backoff ladders, and 200-entry diagnostics log from
//! `Telegram/SourceFiles/mtproto/details/mtproto_websocket_logic.*`.

use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use compact_str::CompactString;
use futures_util::{SinkExt, StreamExt};
use luxurygram_domain::{DcCluster, DcId, ToggleState, WsTransportMode};
use parking_lot::Mutex;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http;
use tokio_tungstenite::tungstenite::protocol::{Message, WebSocketConfig};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::MtprotoError;
use crate::config::{Environment, builtin_dc_ipv4, is_supported_dc};

/// Direct TCP head start when direct connections are healthy or WebSocket is cooling down (`2 s`).
pub const WS_DIRECT_HEAD_START_MS: i64 = 2_000;
/// Cooldown after an explicit HTTP upgrade refusal such as 404 or 403 (`30 min`).
pub const WS_REFUSED_COOLDOWN_MS: i64 = 30 * 60 * 1_000;
/// Initial WebSocket network-failure backoff (`30 s`).
pub const WS_FAIL_BACKOFF_BASE_MS: i64 = 30 * 1_000;
/// Maximum WebSocket network-failure backoff (`15 min`).
pub const WS_FAIL_BACKOFF_MAX_MS: i64 = 15 * 60 * 1_000;
/// Initial delay before re-probing direct TCP while routing over WebSocket (`5 min`).
pub const WS_DIRECT_PROBE_FIRST_MS: i64 = 5 * 60 * 1_000;
/// Maximum interval between direct TCP re-probes (`60 min`).
pub const WS_DIRECT_PROBE_MAX_MS: i64 = 60 * 60 * 1_000;
/// Initial WebSocket-only window when an established direct TCP session stalls (`2 min`).
pub const WS_TCP_STALL_BASE_MS: i64 = 2 * 60 * 1_000;
/// Maximum WebSocket-only window after repeated TCP stalls (`30 min`).
pub const WS_TCP_STALL_MAX_MS: i64 = 30 * 60 * 1_000;
/// Handshake deadline covering TCP + TLS + HTTP 101 upgrade (`6 s`).
pub const WS_HANDSHAKE_TIMEOUT_MS: i64 = 6_000;
/// Idle WebSocket ping cadence (`30 s`).
pub const WS_PING_INTERVAL_MS: i64 = 30_000;
/// Maximum wait for a WebSocket Pong before flagging a blackholed socket (`10 s`).
pub const WS_PONG_TIMEOUT_MS: i64 = 10_000;
/// Maximum accepted HTTP upgrade response header size (`8 KiB`).
pub const WS_MAX_HEAD_BYTES: usize = 8_192;
/// Maximum accepted RFC 6455 frame payload length (`16 MiB`).
pub const WS_MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
/// Capacity of the in-memory WebSocket diagnostics log ring buffer.
pub const WS_LOG_CAPACITY: usize = 200;
/// Pinned `kws` front IP serving every Telegram datacenter by TLS SNI.
pub const WS_PINNED_FRONT_IP: Ipv4Addr = Ipv4Addr::new(149, 154, 167, 220);
/// HTTPS/WSS port used for all `kws` connections.
pub const WS_PORT: u16 = 443;
/// Required WebSocket subprotocol negotiated with Telegram `kws` edges.
pub const WS_SUBPROTOCOL: &str = "binary";
/// Media transfer socket buffer target (`2 MiB`).
pub const WS_FILES_BUFFER_BYTES: usize = 2 * 1024 * 1024;

#[expect(
    deprecated,
    reason = "ring CryptoProvider intentionally pinned to avoid aws-lc-rs NASM/CMake Windows toolchain requirement"
)]
pub(crate) fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Installs the pure-Rust/asm `ring` crypto provider for `rustls` once per process.
///
/// Safe to call repeatedly across threads and tests; subsequent calls are no-ops.
pub fn ensure_rustls_ring_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = ring_provider().install_default();
    }
}

/// Computes the `kws` SNI hostname for `(dc, cluster)`.
///
/// DC `203` shares front `2` (`kws2.web.telegram.org`), and [`DcCluster::Media`] appends `-1`.
pub fn ws_host(dc: DcId, cluster: DcCluster) -> CompactString {
    let front = if dc.get() == 203 { 2 } else { dc.get() };
    let suffix = match cluster {
        DcCluster::Main => "",
        _ => "-1",
    };
    CompactString::from(format!("kws{front}{suffix}.web.telegram.org"))
}

/// Returns the WebSocket upgrade request path for `env`.
pub const fn ws_path(env: Environment) -> &'static str {
    match env {
        Environment::Prod => "/apiws",
        Environment::Test => "/apiws_test",
    }
}

/// Formats the canonical `wss://` endpoint URL for `(dc, cluster, env)`.
pub fn ws_uri(dc: DcId, cluster: DcCluster, env: Environment) -> String {
    let host = ws_host(dc, cluster);
    let path = ws_path(env);
    format!("wss://{host}{path}")
}

/// Returns whether Telegram exposes a built-in WebSocket edge for `(dc, env)`.
pub const fn ws_dc_supported(dc: u16, env: Environment) -> bool {
    is_supported_dc(dc, env)
}

/// Returns the built-in fallback IPv4 address used when DC options omit an IPv4 address.
pub fn ws_default_ip(dc: u16, env: Environment) -> Option<IpAddr> {
    builtin_dc_ipv4(dc, env).map(IpAddr::V4)
}

/// Orders unique candidate IPs: pinned front IP, `DcOptions` IPv4, built-in IPv4, then IPv6.
pub fn ws_candidate_ips(
    dc: DcId,
    env: Environment,
    option_ipv4: Option<IpAddr>,
    option_ipv6: Option<IpAddr>,
) -> Vec<IpAddr> {
    let mut out = Vec::with_capacity(4);
    let push_unique = |list: &mut Vec<IpAddr>, ip: IpAddr| {
        if !list.contains(&ip) {
            list.push(ip);
        }
    };
    push_unique(&mut out, IpAddr::V4(WS_PINNED_FRONT_IP));
    if let Some(ip) = option_ipv4 {
        push_unique(&mut out, ip);
    }
    if let Some(ip) = ws_default_ip(dc.get(), env) {
        push_unique(&mut out, ip);
    }
    if let Some(ip) = option_ipv6 {
        push_unique(&mut out, ip);
    }
    out
}

/// Policy context gating when built-in WebSocket `MTProto` may participate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WsGateContext {
    /// Explicit SOCKS5, HTTP, `MTProto`, or Web proxy is enabled.
    pub proxy_active: ToggleState,
    /// System proxy is configured.
    pub system_proxy_active: ToggleState,
    /// Target datacenter is special/CDN rather than regular primary/media DC.
    pub special_or_cdn_dc: ToggleState,
    /// Session is tearing down keys during logout (`Mode::KeysDestroyer`).
    pub keys_destroyer: ToggleState,
}

impl Default for WsGateContext {
    fn default() -> Self {
        Self::direct()
    }
}

impl WsGateContext {
    /// Direct unproxied non-CDN connection context.
    pub const fn direct() -> Self {
        Self {
            proxy_active: ToggleState::Disabled,
            system_proxy_active: ToggleState::Disabled,
            special_or_cdn_dc: ToggleState::Disabled,
            keys_destroyer: ToggleState::Disabled,
        }
    }
}

/// Returns whether WebSocket `MTProto` is allowed for `(mode, dc, env, ctx)`.
pub const fn ws_allowed(
    mode: WsTransportMode,
    dc: u16,
    env: Environment,
    ctx: WsGateContext,
) -> bool {
    !matches!(mode, WsTransportMode::Off)
        && !ctx.proxy_active.is_enabled()
        && !ctx.system_proxy_active.is_enabled()
        && !ctx.special_or_cdn_dc.is_enabled()
        && !ctx.keys_destroyer.is_enabled()
        && ws_dc_supported(dc, env)
}

/// Builds the deterministic HTTP/1.1 WebSocket upgrade request carrying `Sec-WebSocket-Protocol: binary`.
pub fn ws_upgrade_request(host: &str, path: &str, key: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Protocol: {WS_SUBPROTOCOL}\r\n\
         \r\n"
    )
}

/// Computes the expected RFC 6455 `Sec-WebSocket-Accept` digest for `request_key`.
pub fn ws_derive_accept_key(request_key: &str) -> String {
    tungstenite::handshake::derive_accept_key(request_key.as_bytes())
}

/// Outcome of parsing an HTTP/1.1 WebSocket upgrade response header block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WsHandshakeStatus {
    /// Valid `101 Switching Protocols` with matching `Sec-WebSocket-Accept` and `binary` subprotocol.
    Ok,
    /// Incomplete HTTP header block; read more bytes.
    NeedMore,
    /// Non-101 HTTP response; counts as explicit route refusal.
    Refused,
    /// Missing or mismatched `Upgrade`, `Connection`, `Sec-WebSocket-Accept`, or `Sec-WebSocket-Protocol`.
    BadAccept,
    /// Response header exceeded [`WS_MAX_HEAD_BYTES`].
    TooLarge,
}

/// Parsed HTTP upgrade response metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsHandshakeResult {
    /// Handshake validation outcome.
    pub status: WsHandshakeStatus,
    /// Byte count consumed through `\r\n\r\n`.
    pub consumed: usize,
    /// HTTP status line trimmed of trailing CRLF.
    pub status_line: String,
}

/// Parses and validates an RFC 6455 upgrade response header block.
pub fn ws_parse_upgrade_response(head: &[u8], expected_accept: &str) -> WsHandshakeResult {
    let text = String::from_utf8_lossy(head);
    let Some(end) = text.find("\r\n\r\n") else {
        let status = if head.len() >= WS_MAX_HEAD_BYTES {
            WsHandshakeStatus::TooLarge
        } else {
            WsHandshakeStatus::NeedMore
        };
        return WsHandshakeResult {
            status,
            consumed: 0,
            status_line: String::new(),
        };
    };

    if end + 4 > WS_MAX_HEAD_BYTES {
        return WsHandshakeResult {
            status: WsHandshakeStatus::TooLarge,
            consumed: 0,
            status_line: String::new(),
        };
    }

    let consumed = end + 4;
    let header_block = &text[..end + 2];
    let Some(status_end) = header_block.find("\r\n") else {
        return WsHandshakeResult {
            status: WsHandshakeStatus::Refused,
            consumed,
            status_line: String::new(),
        };
    };
    let status_line = header_block[..status_end].to_owned();
    let rest = &header_block[status_end + 2..];

    let status_code = status_line.split(' ').nth(1).unwrap_or("");
    if !status_line.starts_with("HTTP/1.") || status_code != "101" {
        return WsHandshakeResult {
            status: WsHandshakeStatus::Refused,
            consumed,
            status_line,
        };
    }

    let mut accepted = false;
    let mut binary = false;
    let mut upgrade = false;
    let mut connection = false;

    for line in rest.split("\r\n") {
        if line.is_empty() {
            continue;
        }
        let Some((name, raw_val)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let value = raw_val.trim();
        if name.eq_ignore_ascii_case("sec-websocket-accept") {
            accepted = value == expected_accept;
        } else if name.eq_ignore_ascii_case("sec-websocket-protocol") {
            binary = value.eq_ignore_ascii_case(WS_SUBPROTOCOL);
        } else if name.eq_ignore_ascii_case("upgrade") {
            upgrade = value.eq_ignore_ascii_case("websocket");
        } else if name.eq_ignore_ascii_case("connection") {
            connection = value
                .split(',')
                .any(|tok| tok.trim().eq_ignore_ascii_case("upgrade"));
        }
    }

    let status = if accepted && binary && upgrade && connection {
        WsHandshakeStatus::Ok
    } else {
        WsHandshakeStatus::BadAccept
    };
    WsHandshakeResult {
        status,
        consumed,
        status_line,
    }
}

/// RFC 6455 opcodes permitted on `kws` binary `MTProto` streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum WsOpcode {
    /// Continuation frame (`0x0`).
    Cont = 0x0,
    /// UTF-8 text frame (`0x1`, forbidden by Telegram `kws` server decoding).
    Text = 0x1,
    /// Binary frame (`0x2`).
    Binary = 0x2,
    /// Connection close frame (`0x8`).
    Close = 0x8,
    /// Heartbeat ping frame (`0x9`).
    Ping = 0x9,
    /// Heartbeat pong frame (`0xA`).
    Pong = 0xA,
}

impl WsOpcode {
    const fn from_nibble(raw: u8) -> Option<Self> {
        match raw & 0x0F {
            0x0 => Some(Self::Cont),
            0x1 => Some(Self::Text),
            0x2 => Some(Self::Binary),
            0x8 => Some(Self::Close),
            0x9 => Some(Self::Ping),
            0xA => Some(Self::Pong),
            _ => None,
        }
    }

    const fn as_byte(self) -> u8 {
        match self {
            Self::Cont => 0x0,
            Self::Text => 0x1,
            Self::Binary => 0x2,
            Self::Close => 0x8,
            Self::Ping => 0x9,
            Self::Pong => 0xA,
        }
    }

    const fn is_control(self) -> bool {
        (self.as_byte() & 0x08) != 0
    }
}

/// Encodes a client-masked FIN WebSocket frame.
pub fn ws_encode_frame(opcode: WsOpcode, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let size = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x80 | opcode.as_byte());

    let mask_bit = 0x80_u8;
    if size < 126 {
        let len_byte = size.to_be_bytes()[7];
        out.push(mask_bit | len_byte);
    } else if u16::try_from(size).is_ok() {
        out.push(mask_bit | 0x7E);
        let be = size.to_be_bytes();
        out.extend_from_slice(&be[6..8]);
    } else {
        out.push(mask_bit | 127);
        out.extend_from_slice(&size.to_be_bytes());
    }

    out.extend_from_slice(&mask);
    for (idx, &byte) in payload.iter().enumerate() {
        out.push(byte ^ mask[idx & 3]);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecoderState {
    Open,
    Closed,
    Failed,
}

/// Streaming RFC 6455 decoder enforcing Telegram's strict binary-only server frame rules.
#[derive(Debug)]
pub struct WsFrameDecoder {
    input: Vec<u8>,
    input_offset: usize,
    payload: Vec<u8>,
    payload_offset: usize,
    pongs: Vec<Vec<u8>>,
    fragmented: bool,
    received_any_payload: bool,
    state: DecoderState,
}

impl Default for WsFrameDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl WsFrameDecoder {
    /// Creates an empty [`WsFrameDecoder`].
    pub fn new() -> Self {
        Self {
            input: Vec::new(),
            input_offset: 0,
            payload: Vec::new(),
            payload_offset: 0,
            pongs: Vec::new(),
            fragmented: false,
            received_any_payload: false,
            state: DecoderState::Open,
        }
    }

    /// Feeds incoming bytes from the TLS stream and parses all complete frames.
    pub fn feed(&mut self, bytes: &[u8]) {
        if self.state != DecoderState::Open {
            return;
        }
        self.input.extend_from_slice(bytes);
        while self.state == DecoderState::Open && self.parse_next_frame() {}
        if self.input_offset > 0 {
            self.input.drain(..self.input_offset);
            self.input_offset = 0;
        }
    }

    fn parse_next_frame(&mut self) -> bool {
        let data = &self.input[self.input_offset..];
        if data.len() < 2 {
            return false;
        }
        let b0 = data[0];
        let b1 = data[1];
        if (b0 & 0x70) != 0 || (b1 & 0x80) != 0 {
            self.state = DecoderState::Failed;
            return false;
        }
        let Some(opcode) = WsOpcode::from_nibble(b0) else {
            self.state = DecoderState::Failed;
            return false;
        };

        let fin = (b0 & 0x80) != 0;
        let short_len = b1 & 0x7F;
        let mut header_len = 2_usize;
        let frame_len: usize = if short_len == 126 {
            if data.len() < 4 {
                return false;
            }
            header_len = 4;
            usize::from(u16::from_be_bytes([data[2], data[3]]))
        } else if short_len == 127 {
            if data.len() < 10 {
                return false;
            }
            header_len = 10;
            let raw = u64::from_be_bytes([
                data[2], data[3], data[4], data[5], data[6], data[7], data[8], data[9],
            ]);
            let Ok(len_usize) = usize::try_from(raw) else {
                self.state = DecoderState::Failed;
                return false;
            };
            len_usize
        } else {
            usize::from(short_len)
        };

        if frame_len > WS_MAX_FRAME_BYTES || (opcode.is_control() && (!fin || frame_len > 125)) {
            self.state = DecoderState::Failed;
            return false;
        }
        if data.len() - header_len < frame_len {
            return false;
        }

        let payload_slice = &data[header_len..header_len + frame_len];
        self.input_offset += header_len + frame_len;

        match opcode {
            WsOpcode::Cont => {
                if !self.fragmented {
                    self.state = DecoderState::Failed;
                    return false;
                }
                self.payload.extend_from_slice(payload_slice);
                self.received_any_payload |= !payload_slice.is_empty();
                self.fragmented = !fin;
                true
            }
            WsOpcode::Binary => {
                if self.fragmented {
                    self.state = DecoderState::Failed;
                    return false;
                }
                self.payload.extend_from_slice(payload_slice);
                self.received_any_payload |= !payload_slice.is_empty();
                self.fragmented = !fin;
                true
            }
            WsOpcode::Close => {
                self.state = DecoderState::Closed;
                false
            }
            WsOpcode::Ping => {
                self.pongs.push(payload_slice.to_vec());
                true
            }
            WsOpcode::Pong => true,
            WsOpcode::Text => {
                self.state = DecoderState::Failed;
                false
            }
        }
    }

    /// Returns decoded `MTProto` binary payload bytes waiting to be read.
    pub fn available(&self) -> usize {
        self.payload.len().saturating_sub(self.payload_offset)
    }

    /// Copies up to `out.len()` decoded bytes into `out` and returns the byte count read.
    pub fn read(&mut self, out: &mut [u8]) -> usize {
        let count = out.len().min(self.available());
        if count == 0 {
            return 0;
        }
        out[..count]
            .copy_from_slice(&self.payload[self.payload_offset..self.payload_offset + count]);
        self.payload_offset += count;
        if self.payload_offset == self.payload.len() {
            self.payload.clear();
            self.payload_offset = 0;
        }
        count
    }

    /// Drains all Ping payloads queued for immediate Pong reflection.
    pub fn take_pongs(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.pongs)
    }

    /// Returns `true` when the server sent a Close frame.
    pub const fn is_closed(&self) -> bool {
        matches!(self.state, DecoderState::Closed)
    }

    /// Returns `true` when a framing violation occurred.
    pub const fn is_failed(&self) -> bool {
        matches!(self.state, DecoderState::Failed)
    }

    /// Returns `true` once at least one non-empty `MTProto` binary payload byte arrived.
    pub const fn has_received(&self) -> bool {
        self.received_any_payload
    }
}

/// Payload state indicating whether an active session received at least one `MTProto` payload byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant indicator replacing boolean parameter"
)]
pub enum RoutePayloadState {
    /// Disconnect happened before any server `MTProto` bytes arrived.
    NoPayloadYet,
    /// Session already carried at least one server `MTProto` byte.
    ReceivedPayload,
}

/// Returns whether a write-silence interval warrants sending an active Ping.
pub const fn ws_ping_due(last_write_ms: i64, now_ms: i64) -> bool {
    now_ms - last_write_ms >= WS_PING_INTERVAL_MS
}

/// Returns whether either read or write idleness reached [`WS_PING_INTERVAL_MS`].
pub const fn ws_idle_ping_due(last_read_ms: i64, last_write_ms: i64, now_ms: i64) -> bool {
    (now_ms - last_read_ms >= WS_PING_INTERVAL_MS)
        || (now_ms - last_write_ms >= WS_PING_INTERVAL_MS)
}

/// Returns whether an unanswered Ping timed out past [`WS_PONG_TIMEOUT_MS`].
pub const fn ws_pong_timed_out(awaiting_pong_since_ms: i64, now_ms: i64) -> bool {
    (awaiting_pong_since_ms > 0) && (now_ms - awaiting_pong_since_ms >= WS_PONG_TIMEOUT_MS)
}

/// Only failures prior to the first `MTProto` payload byte mark the WebSocket route bad.
pub const fn ws_counts_as_route_failure(state: RoutePayloadState) -> bool {
    matches!(state, RoutePayloadState::NoPayloadYet)
}

/// Ordered failure outcome across parallel WebSocket connection racers in a single round.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum WsFailure {
    /// No racer failed.
    #[default]
    None,
    /// TCP/TLS/timeout failure before payload arrived.
    Network,
    /// HTTP upgrade explicitly refused (`101` not returned).
    Refused,
    /// At least one racer carried `MTProto` payload bytes.
    Worked,
}

/// Collapses all WebSocket racers within one connect round so each round updates route memory once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WsRound {
    racers: u32,
    failure: WsFailure,
    worked: bool,
}

impl WsRound {
    /// Registers an active racer in the current round.
    pub const fn add(&mut self) {
        self.racers = self.racers.saturating_add(1);
    }

    /// Records a racer outcome and returns the combined round verdict when the final racer ends.
    pub fn ended(&mut self, racer: WsFailure) -> WsFailure {
        if self.racers == 0 {
            return WsFailure::None;
        }
        if racer == WsFailure::Worked {
            self.worked = true;
        } else if racer > self.failure {
            self.failure = racer;
        }
        self.racers -= 1;
        if self.racers > 0 {
            return WsFailure::None;
        }
        let verdict = if self.worked {
            WsFailure::None
        } else {
            self.failure
        };
        *self = Self::default();
        verdict
    }
}

/// Unique key partitioning WebSocket vs Direct TCP route memory (`dc`, `cluster`, `environment`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WsKey {
    /// Telegram datacenter ID.
    pub dc: DcId,
    /// Primary RPC or media cluster.
    pub cluster: DcCluster,
    /// Production or test network.
    pub environment: Environment,
}

impl Ord for WsKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        const fn cluster_rank(c: DcCluster) -> u8 {
            match c {
                DcCluster::Main => 0,
                DcCluster::Media => 1,
                _ => 2,
            }
        }
        (self.dc, cluster_rank(self.cluster), self.environment).cmp(&(
            other.dc,
            cluster_rank(other.cluster),
            other.environment,
        ))
    }
}

impl PartialOrd for WsKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl WsKey {
    /// Creates a [`WsKey`].
    pub const fn new(dc: DcId, cluster: DcCluster, environment: Environment) -> Self {
        Self {
            dc,
            cluster,
            environment,
        }
    }

    /// Formats concise log key matching C++ `WsKeyName` (e.g. `"dc2 media"`).
    pub fn display_name(self) -> CompactString {
        let media = match self.cluster {
            DcCluster::Main => "",
            DcCluster::Media => " media",
            _ => " other",
        };
        let test = match self.environment {
            Environment::Prod => "",
            Environment::Test => " test",
        };
        CompactString::from(format!("dc{}{media}{test}", self.dc.get()))
    }
}

/// Current winning route remembered for a [`WsKey`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WsRoute {
    /// No winning route recorded yet.
    #[default]
    Unknown,
    /// Direct TCP won the previous connect race.
    Direct,
    /// Built-in WebSocket won the previous connect race.
    WebSocket,
}

impl WsRoute {
    /// Human-readable route label used in diagnostics logs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Direct => "Direct",
            Self::WebSocket => "WebSocket",
        }
    }
}

/// Connection race plan computed by [`WsRouteTable::decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WsDecision {
    /// Whether direct TCP should participate in this round.
    pub use_tcp: bool,
    /// Whether WebSocket should participate in this round.
    pub use_ws: bool,
    /// Head-start delay (`0` or [`WS_DIRECT_HEAD_START_MS`]) before launching WebSocket.
    pub ws_delay_ms: i64,
}

/// Per-key backoff and stall ladder state stored inside [`WsRouteTable`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WsRouteState {
    /// Current winning transport route.
    pub route: WsRoute,
    /// Consecutive WebSocket failures since last success.
    pub ws_failures: u32,
    /// Timestamp until which direct TCP receives a head start ahead of WebSocket.
    pub ws_cooldown_until_ms: i64,
    /// Next timestamp when direct TCP should be re-probed alongside WebSocket.
    pub direct_probe_at_ms: i64,
    /// Current exponential direct re-probe step (`5m -> 60m`).
    pub direct_probe_step_ms: i64,
    /// Consecutive post-handshake direct TCP stalls.
    pub tcp_stalls: u32,
    /// Timestamp until which WebSocket bypasses direct TCP completely (`2m -> 30m`).
    pub tcp_stall_until_ms: i64,
}

/// Semantic transport outcome reported to [`WsRouteTable::succeeded`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed transport choice replacing raw bool parameter"
)]
pub enum RouteTransport {
    /// Direct TCP transport won.
    Direct,
    /// Built-in WebSocket transport won.
    WebSocket,
}

/// Whether direct TCP was offered alongside WebSocket in the completed round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed flag enum replacing raw bool parameter"
)]
pub enum TcpProbeOffered {
    /// Pure WebSocket reconnect without a TCP racer.
    No,
    /// Direct TCP raced alongside WebSocket (re-probe check).
    Yes,
}

/// Whether a WebSocket failure was an explicit HTTP refusal or a network/TLS failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed failure distinction replacing raw bool parameter"
)]
pub enum WsRejectKind {
    /// TCP, TLS, timeout, or bad frame before first payload byte.
    Network,
    /// Explicit non-101 HTTP refusal.
    Refused,
}

/// Thread-safe route table deciding TCP vs WebSocket race timing and cooldown ladders.
#[derive(Debug, Default)]
pub struct WsRouteTable {
    states: Mutex<BTreeMap<WsKey, WsRouteState>>,
}

impl WsRouteTable {
    /// Creates an empty [`WsRouteTable`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Decides which transports race and whether WebSocket waits [`WS_DIRECT_HEAD_START_MS`].
    pub fn decide(&self, key: WsKey, mode: WsTransportMode, now_ms: i64) -> WsDecision {
        match mode {
            WsTransportMode::Off => WsDecision {
                use_tcp: true,
                use_ws: false,
                ws_delay_ms: 0,
            },
            WsTransportMode::Always => WsDecision {
                use_tcp: false,
                use_ws: true,
                ws_delay_ms: 0,
            },
            WsTransportMode::Auto | _ => {
                let state = self.states.lock().get(&key).copied().unwrap_or_default();
                let cooling = now_ms < state.ws_cooldown_until_ms;
                let tcp_stalling = now_ms < state.tcp_stall_until_ms;
                let use_tcp = cooling
                    || (!tcp_stalling
                        && (state.route != WsRoute::WebSocket
                            || now_ms >= state.direct_probe_at_ms));
                let ws_delay_ms = if use_tcp && (state.route == WsRoute::Direct || cooling) {
                    WS_DIRECT_HEAD_START_MS
                } else {
                    0
                };
                WsDecision {
                    use_tcp,
                    use_ws: true,
                    ws_delay_ms,
                }
            }
        }
    }

    /// Records a successful connection carrying payload and returns the prior [`WsRoute`].
    pub fn succeeded(
        &self,
        key: WsKey,
        transport: RouteTransport,
        now_ms: i64,
        tcp_offered: TcpProbeOffered,
    ) -> WsRoute {
        let mut guard = self.states.lock();
        let state = guard.entry(key).or_default();
        let prior = state.route;
        state.ws_failures = 0;

        match transport {
            RouteTransport::Direct => {
                state.route = WsRoute::Direct;
                state.direct_probe_step_ms = 0;
            }
            RouteTransport::WebSocket => {
                state.route = WsRoute::WebSocket;
                state.ws_cooldown_until_ms = 0;
                if prior != WsRoute::WebSocket {
                    state.direct_probe_step_ms = WS_DIRECT_PROBE_FIRST_MS;
                } else if tcp_offered == TcpProbeOffered::Yes {
                    state.direct_probe_step_ms = state
                        .direct_probe_step_ms
                        .saturating_mul(2)
                        .clamp(WS_DIRECT_PROBE_FIRST_MS, WS_DIRECT_PROBE_MAX_MS);
                } else {
                    return prior;
                }
                state.direct_probe_at_ms = now_ms.saturating_add(state.direct_probe_step_ms);
            }
        }
        prior
    }

    /// Records a WebSocket pre-payload failure and updates backoff/refused cooldown.
    pub fn failed(&self, key: WsKey, kind: WsRejectKind, now_ms: i64) -> WsRoute {
        let mut guard = self.states.lock();
        let state = guard.entry(key).or_default();
        let prior = state.route;
        state.tcp_stall_until_ms = state.tcp_stall_until_ms.min(now_ms);

        match kind {
            WsRejectKind::Refused => {
                state.ws_cooldown_until_ms = now_ms.saturating_add(WS_REFUSED_COOLDOWN_MS);
                state.ws_failures = 0;
                if state.route == WsRoute::WebSocket {
                    state.route = WsRoute::Unknown;
                }
            }
            WsRejectKind::Network => {
                state.ws_failures = state.ws_failures.saturating_add(1);
                let shift = state.ws_failures.min(6).saturating_sub(1);
                let backoff = WS_FAIL_BACKOFF_BASE_MS.saturating_mul(1_i64 << shift);
                state.ws_cooldown_until_ms =
                    now_ms.saturating_add(backoff.min(WS_FAIL_BACKOFF_MAX_MS));
                if state.route == WsRoute::WebSocket && state.ws_failures >= 2 {
                    state.route = WsRoute::Unknown;
                }
            }
        }
        prior
    }

    /// Records a post-handshake session stall and updates the DPI stall bypass window.
    pub fn stalled(&self, key: WsKey, transport: RouteTransport, now_ms: i64) -> WsRoute {
        let mut guard = self.states.lock();
        let state = guard.entry(key).or_default();
        let prior = state.route;

        let expected_route = match transport {
            RouteTransport::Direct => WsRoute::Direct,
            RouteTransport::WebSocket => WsRoute::WebSocket,
        };
        if state.route == expected_route {
            state.route = WsRoute::Unknown;
        }

        if transport == RouteTransport::WebSocket {
            state.tcp_stall_until_ms = state.tcp_stall_until_ms.min(now_ms);
            return prior;
        }

        if now_ms.saturating_sub(state.tcp_stall_until_ms) > WS_TCP_STALL_MAX_MS {
            state.tcp_stalls = 0;
        }
        state.tcp_stalls = state.tcp_stalls.saturating_add(1);
        let shift = state.tcp_stalls.min(5).saturating_sub(1);
        let window = WS_TCP_STALL_BASE_MS.saturating_mul(1_i64 << shift);
        state.tcp_stall_until_ms = now_ms.saturating_add(window.min(WS_TCP_STALL_MAX_MS));
        prior
    }

    /// Returns the remembered [`WsRoute`] for `key`.
    pub fn route(&self, key: WsKey) -> WsRoute {
        self.states
            .lock()
            .get(&key)
            .map_or(WsRoute::Unknown, |state| state.route)
    }

    /// Clears all route state (e.g. on network change or proxy toggle).
    pub fn reset(&self) {
        self.states.lock().clear();
    }

    /// Returns a point-in-time snapshot of all route entries.
    pub fn snapshot(&self) -> Vec<(WsKey, WsRouteState)> {
        self.states.lock().iter().map(|(&k, &v)| (k, v)).collect()
    }
}

/// Bounded 200-entry WebSocket diagnostics log ring buffer (never logs secrets or payloads).
#[derive(Debug, Default)]
pub struct WsLog {
    lines: Mutex<VecDeque<String>>,
    revision: AtomicU64,
}

impl WsLog {
    /// Creates an empty [`WsLog`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one diagnostic line, evicting oldest entries past [`WS_LOG_CAPACITY`].
    pub fn add(&self, line: impl Into<String>) {
        let mut guard = self.lines.lock();
        if guard.len() >= WS_LOG_CAPACITY {
            guard.pop_front();
        }
        guard.push_back(line.into());
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    /// Appends a formatted line prefixed with `key.display_name()`.
    pub fn add_for_key(&self, key: WsKey, message: &str) {
        self.add(format!("{} {message}", key.display_name()));
    }

    /// Returns all retained log lines oldest-first.
    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().iter().cloned().collect()
    }

    /// Clears all retained log lines.
    pub fn clear(&self) {
        self.lines.lock().clear();
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    /// Returns the monotonic modification revision counter.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }
}

/// Builds a `tungstenite` HTTP GET upgrade request targeting `wss://{host}{path}` with `binary` protocol.
///
/// # Errors
///
/// Returns [`MtprotoError::WebSocketHandshake`] if `host` or `path` yields an invalid URI/header.
pub fn build_ws_http_request(host: &str, path: &str) -> Result<http::Request<()>, MtprotoError> {
    let uri = format!("wss://{host}{path}");
    let mut request = uri
        .into_client_request()
        .map_err(|err| MtprotoError::WebSocketHandshake(err.to_string()))?;
    let proto_val = http::HeaderValue::from_static(WS_SUBPROTOCOL);
    request
        .headers_mut()
        .insert("sec-websocket-protocol", proto_val);
    Ok(request)
}

/// Live async WebSocket `MTProto` binary stream backed by `tokio-tungstenite` and `tokio-rustls`.
#[derive(Debug)]
pub struct WsMtprotoStream {
    stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
    key: WsKey,
    target_host: CompactString,
    connected_ip: IpAddr,
}

impl WsMtprotoStream {
    /// Connects over pinned/candidate IPs with mandatory TLS SNI=`host` and `Sec-WebSocket-Protocol: binary`.
    ///
    /// For [`DcCluster::Media`], if the `-1` media edge fails or refuses the handshake, retries once
    /// against the non-suffixed main edge hostname (`kws{front}.web.telegram.org`) while keeping the
    /// route key's media flag intact.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::WebSocketHandshake`] or [`MtprotoError::Io`] after updating
    /// `route_table` and `log` when all candidate IPs fail.
    pub async fn connect_pinned(
        key: WsKey,
        candidates: &[IpAddr],
        route_table: &WsRouteTable,
        log: &WsLog,
        now_ms: i64,
    ) -> Result<(Self, u32), MtprotoError> {
        ensure_rustls_ring_provider();

        let primary_host = ws_host(key.dc, key.cluster);
        let hosts: Vec<CompactString> = match key.cluster {
            DcCluster::Main => vec![primary_host],
            DcCluster::Media | _ => vec![primary_host, ws_host(key.dc, DcCluster::Main)],
        };

        let mut round = WsRound::default();
        let mut last_err =
            MtprotoError::WebSocketHandshake("no WebSocket candidates available".into());
        let deadline =
            Duration::from_millis(u64::try_from(WS_HANDSHAKE_TIMEOUT_MS).unwrap_or(6_000));

        for host in hosts {
            for &ip in candidates {
                round.add();
                log.add_for_key(key, &format!("ws {ip} sni={host}"));
                let started = Instant::now();
                let attempt = timeout(
                    deadline,
                    Self::connect_single(key, ip, host.as_str(), ws_path(key.environment)),
                )
                .await;

                match attempt {
                    Ok(Ok(stream)) => {
                        let rtt_ms =
                            u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
                        let _ = round.ended(WsFailure::Worked);
                        log.add_for_key(key, &format!("upgraded in {rtt_ms}ms"));
                        route_table.succeeded(
                            key,
                            RouteTransport::WebSocket,
                            now_ms,
                            TcpProbeOffered::No,
                        );
                        return Ok((stream, rtt_ms));
                    }
                    Ok(Err((err, racer_fail))) => {
                        log.add_for_key(key, &format!("ws error ({ip}): {err}"));
                        let combined = round.ended(racer_fail);
                        if combined == WsFailure::Refused {
                            route_table.failed(key, WsRejectKind::Refused, now_ms);
                        } else if combined == WsFailure::Network {
                            route_table.failed(key, WsRejectKind::Network, now_ms);
                        }
                        last_err = err;
                    }
                    Err(_) => {
                        log.add_for_key(key, &format!("handshake timeout ({ip})"));
                        let combined = round.ended(WsFailure::Network);
                        if combined == WsFailure::Network {
                            route_table.failed(key, WsRejectKind::Network, now_ms);
                        }
                        last_err = MtprotoError::Timeout {
                            operation: "websocket handshake",
                        };
                    }
                }
            }
        }

        Err(last_err)
    }

    async fn connect_single(
        key: WsKey,
        ip: IpAddr,
        host: &str,
        path: &str,
    ) -> Result<Self, (MtprotoError, WsFailure)> {
        let addr = SocketAddr::new(ip, WS_PORT);
        let tcp = TcpStream::connect(addr)
            .await
            .map_err(|err| (MtprotoError::Io(err), WsFailure::Network))?;
        let _ = tcp.set_nodelay(true);

        let request = build_ws_http_request(host, path).map_err(|err| (err, WsFailure::Network))?;

        let ws_cfg = WebSocketConfig::default()
            .read_buffer_size(128 * 1024)
            .write_buffer_size(128 * 1024);

        match tokio_tungstenite::client_async_tls_with_config(request, tcp, Some(ws_cfg), None)
            .await
        {
            Ok((stream, response)) => {
                let negotiated_binary = response
                    .headers()
                    .get("sec-websocket-protocol")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|proto| proto.eq_ignore_ascii_case(WS_SUBPROTOCOL));
                if !negotiated_binary {
                    return Err((
                        MtprotoError::WebSocketHandshake(
                            "missing `Sec-WebSocket-Protocol: binary` in 101 response".into(),
                        ),
                        WsFailure::Refused,
                    ));
                }
                Ok(Self {
                    stream,
                    key,
                    target_host: CompactString::from(host),
                    connected_ip: ip,
                })
            }
            Err(tungstenite::Error::Http(resp)) => Err((
                MtprotoError::WebSocketHandshake(format!("HTTP {}", resp.status())),
                WsFailure::Refused,
            )),
            Err(err) => Err((
                MtprotoError::WebSocketHandshake(err.to_string()),
                WsFailure::Network,
            )),
        }
    }

    /// Connects a plain unencrypted loopback `ws://` stream for local integration tests.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::WebSocketHandshake`] or [`MtprotoError::Io`] on failure.
    pub async fn connect_loopback_plain(
        addr: SocketAddr,
        path: &str,
        key: WsKey,
    ) -> Result<Self, MtprotoError> {
        let uri = format!("ws://{addr}{path}");
        let mut request = uri
            .into_client_request()
            .map_err(|err| MtprotoError::WebSocketHandshake(err.to_string()))?;
        request.headers_mut().insert(
            "sec-websocket-protocol",
            http::HeaderValue::from_static(WS_SUBPROTOCOL),
        );
        let tcp = TcpStream::connect(addr).await?;
        let (stream, response) =
            tokio_tungstenite::client_async_tls_with_config(request, tcp, None, None)
                .await
                .map_err(|err| MtprotoError::WebSocketHandshake(err.to_string()))?;
        let negotiated = response
            .headers()
            .get("sec-websocket-protocol")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case(WS_SUBPROTOCOL));
        if !negotiated {
            return Err(MtprotoError::WebSocketHandshake(
                "loopback server did not negotiate binary subprotocol".into(),
            ));
        }
        Ok(Self {
            stream,
            key,
            target_host: CompactString::from(addr.ip().to_string()),
            connected_ip: addr.ip(),
        })
    }

    /// Sends one `MTProto` binary packet as a WebSocket binary frame.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::WebSocketHandshake`] if writing or flushing fails.
    pub async fn send_binary(&mut self, payload: &[u8]) -> Result<(), MtprotoError> {
        self.stream
            .send(Message::Binary(Bytes::copy_from_slice(payload)))
            .await
            .map_err(|err| MtprotoError::WebSocketHandshake(err.to_string()))
    }

    /// Sends an explicit WebSocket Ping frame for idle liveness probing.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::WebSocketHandshake`] if sending fails.
    pub async fn send_ping(&mut self, payload: &[u8]) -> Result<(), MtprotoError> {
        self.stream
            .send(Message::Ping(Bytes::copy_from_slice(payload)))
            .await
            .map_err(|err| MtprotoError::WebSocketHandshake(err.to_string()))
    }

    /// Receives the next `MTProto` binary frame payload, transparently replying to Pings.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::WebSocketHandshake`] on text frame violation or socket error.
    pub async fn recv_binary(&mut self) -> Result<Option<Bytes>, MtprotoError> {
        while let Some(item) = self.stream.next().await {
            let msg = item.map_err(|err| MtprotoError::WebSocketHandshake(err.to_string()))?;
            match msg {
                Message::Binary(bytes) => return Ok(Some(bytes)),
                Message::Ping(data) => {
                    self.stream
                        .send(Message::Pong(data))
                        .await
                        .map_err(|err| MtprotoError::WebSocketHandshake(err.to_string()))?;
                }
                Message::Pong(_) | Message::Frame(_) => {}
                Message::Close(_) => return Ok(None),
                Message::Text(_) => {
                    return Err(MtprotoError::WebSocketHandshake(
                        "unexpected text frame on binary MTProto WebSocket".into(),
                    ));
                }
            }
        }
        Ok(None)
    }

    /// Returns the route key associated with this connection.
    pub const fn key(&self) -> WsKey {
        self.key
    }

    /// Returns the TLS SNI / HTTP `Host` header used to establish this stream.
    pub fn target_host(&self) -> &str {
        &self.target_host
    }

    /// Returns the remote IP address connected by TCP.
    pub const fn connected_ip(&self) -> IpAddr {
        self.connected_ip
    }

    /// Closes the WebSocket cleanly.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::WebSocketHandshake`] if closing fails.
    pub async fn close(mut self) -> Result<(), MtprotoError> {
        self.stream
            .close(None)
            .await
            .map_err(|err| MtprotoError::WebSocketHandshake(err.to_string()))
    }
}

/// Probes TLS+WebSocket handshake RTT against `(dc, cluster, env)` and closes cleanly.
///
/// # Errors
///
/// Returns [`MtprotoError`] if all candidates fail to complete the WebSocket upgrade.
pub async fn probe_ws_dc_rtt_ms(
    dc: DcId,
    cluster: DcCluster,
    env: Environment,
    route_table: &WsRouteTable,
    log: &WsLog,
    now_ms: i64,
) -> Result<u32, MtprotoError> {
    let key = WsKey::new(dc, cluster, env);
    let candidates = ws_candidate_ips(dc, env, None, None);
    let (stream, rtt_ms) =
        WsMtprotoStream::connect_pinned(key, &candidates, route_table, log, now_ms).await?;
    let _ = stream.close().await;
    Ok(rtt_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

    const MINUTE_MS: i64 = 60 * 1_000;

    fn server_frame(first: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![first];
        if payload.len() < 126 {
            out.push(u8::try_from(payload.len()).expect("len < 126"));
        } else {
            out.push(126);
            let be = u16::try_from(payload.len())
                .expect("test frame <= u16::MAX")
                .to_be_bytes();
            out.extend_from_slice(&be);
        }
        out.extend_from_slice(payload);
        out
    }

    fn drain_decoder(decoder: &mut WsFrameDecoder) -> Vec<u8> {
        let mut buf = vec![0_u8; decoder.available()];
        let read = decoder.read(&mut buf);
        assert_eq!(read, buf.len(), "should drain exact available payload");
        buf
    }

    #[test]
    fn endpoints_and_candidates_match_cpp_topology() {
        let dc2 = DcId::try_new(2).expect("dc2");
        let dc4 = DcId::try_new(4).expect("dc4");
        assert_eq!(ws_host(dc2, DcCluster::Main), "kws2.web.telegram.org");
        assert_eq!(ws_host(dc4, DcCluster::Media), "kws4-1.web.telegram.org");
        assert_eq!(
            ws_host(DcId::DC203, DcCluster::Main),
            "kws2.web.telegram.org"
        );
        assert_eq!(
            ws_host(DcId::DC203, DcCluster::Media),
            "kws2-1.web.telegram.org"
        );
        assert_eq!(ws_path(Environment::Prod), "/apiws");
        assert_eq!(ws_path(Environment::Test), "/apiws_test");

        for raw_dc in [1_u16, 2, 3, 4, 5, 203] {
            let dc = DcId::try_new(raw_dc).expect("valid dc");
            assert!(ws_dc_supported(raw_dc, Environment::Prod));
            assert!(ws_default_ip(raw_dc, Environment::Prod).is_some());
            let candidates = ws_candidate_ips(dc, Environment::Prod, None, None);
            assert_eq!(candidates.len(), 2, "pinned front + built-in default IP");
            assert_eq!(candidates[0], IpAddr::V4(WS_PINNED_FRONT_IP));
        }

        for raw_dc in [1_u16, 2, 3] {
            assert!(ws_dc_supported(raw_dc, Environment::Test));
            assert_ne!(
                ws_default_ip(raw_dc, Environment::Test),
                ws_default_ip(raw_dc, Environment::Prod),
                "test and prod DC IPs must stay distinct"
            );
        }
        assert!(!ws_dc_supported(4, Environment::Test));
        assert!(!ws_dc_supported(0, Environment::Prod));
        assert!(!ws_dc_supported(6, Environment::Prod));

        let v4 = "149.154.167.51".parse::<IpAddr>().expect("ipv4");
        let v6 = "2001:67c:4e8:f002::a".parse::<IpAddr>().expect("ipv6");
        let ordered = ws_candidate_ips(dc2, Environment::Prod, Some(v4), Some(v6));
        assert_eq!(ordered, vec![IpAddr::V4(WS_PINNED_FRONT_IP), v4, v6]);

        let dedup = ws_candidate_ips(
            dc2,
            Environment::Prod,
            Some(IpAddr::V4(WS_PINNED_FRONT_IP)),
            None,
        );
        assert_eq!(
            dedup,
            vec![
                IpAddr::V4(WS_PINNED_FRONT_IP),
                "149.154.167.51".parse::<IpAddr>().expect("dc2 default"),
            ]
        );
    }

    #[test]
    fn gate_blocks_proxies_cdn_off_mode_and_keys_destroyer() {
        let direct = WsGateContext::direct();
        assert!(ws_allowed(
            WsTransportMode::Auto,
            2,
            Environment::Prod,
            direct
        ));
        assert!(ws_allowed(
            WsTransportMode::Always,
            203,
            Environment::Prod,
            direct
        ));
        assert!(ws_allowed(
            WsTransportMode::Auto,
            3,
            Environment::Test,
            direct
        ));
        assert!(!ws_allowed(
            WsTransportMode::Off,
            2,
            Environment::Prod,
            direct
        ));

        let with_proxy = WsGateContext {
            proxy_active: ToggleState::Enabled,
            ..direct
        };
        assert!(!ws_allowed(
            WsTransportMode::Always,
            2,
            Environment::Prod,
            with_proxy
        ));

        let with_sys_proxy = WsGateContext {
            system_proxy_active: ToggleState::Enabled,
            ..direct
        };
        assert!(!ws_allowed(
            WsTransportMode::Auto,
            2,
            Environment::Prod,
            with_sys_proxy
        ));

        let with_cdn = WsGateContext {
            special_or_cdn_dc: ToggleState::Enabled,
            ..direct
        };
        assert!(!ws_allowed(
            WsTransportMode::Auto,
            2,
            Environment::Prod,
            with_cdn
        ));

        let with_destroyer = WsGateContext {
            keys_destroyer: ToggleState::Enabled,
            ..direct
        };
        assert!(!ws_allowed(
            WsTransportMode::Auto,
            2,
            Environment::Prod,
            with_destroyer
        ));
    }

    #[test]
    fn upgrade_request_and_response_parser_match_rfc6455() {
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        let accept = ws_derive_accept_key(key);
        assert_eq!(accept, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");

        let req = ws_upgrade_request("kws2.web.telegram.org", "/apiws", key);
        assert!(req.starts_with("GET /apiws HTTP/1.1\r\n"));
        assert!(req.contains("Sec-WebSocket-Protocol: binary\r\n"));
        assert!(req.ends_with("\r\n\r\n"));

        let head = b"HTTP/1.1 101 Switching Protocols\r\n\
            upgrade: websocket\r\n\
            CONNECTION: keep-alive, Upgrade\r\n\
            sec-websocket-accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\
            Sec-WebSocket-Protocol: binary\r\n\r\n";
        let mut combined = head.to_vec();
        combined.extend_from_slice(b"\x82\x01x");

        let parsed = ws_parse_upgrade_response(&combined, &accept);
        assert_eq!(parsed.status, WsHandshakeStatus::Ok);
        assert_eq!(parsed.consumed, head.len());

        assert_eq!(
            ws_parse_upgrade_response(&head[..40], &accept).status,
            WsHandshakeStatus::NeedMore
        );
        assert_eq!(
            ws_parse_upgrade_response(b"HTTP/1.1 404 Not Found\r\n\r\n", &accept).status,
            WsHandshakeStatus::Refused
        );
        assert_eq!(
            ws_parse_upgrade_response(
                b"HTTP/1.1 101 OK\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: wrong=\r\nSec-WebSocket-Protocol: binary\r\n\r\n",
                &accept
            )
            .status,
            WsHandshakeStatus::BadAccept
        );
        assert_eq!(
            ws_parse_upgrade_response(&vec![b'a'; 9_000], &accept).status,
            WsHandshakeStatus::TooLarge
        );
    }

    #[test]
    fn frame_codec_handles_fragmentation_pongs_and_rejects_violations() {
        let mask = [0x37, 0xfa, 0x21, 0x3d];
        let encoded = ws_encode_frame(WsOpcode::Binary, b"Hello", mask);
        assert_eq!(encoded.len(), 11);
        assert_eq!(&encoded[..2], &[0x82, 0x85]);
        assert_eq!(&encoded[2..6], &mask);
        for (i, &ch) in b"Hello".iter().enumerate() {
            assert_eq!(encoded[6 + i], ch ^ mask[i & 3]);
        }

        let mut dec = WsFrameDecoder::new();
        assert!(!dec.has_received());
        let mut raw = server_frame(0x82, b"abc");
        raw.extend_from_slice(&server_frame(0x82, &vec![b'z'; 300]));
        for &byte in &raw {
            dec.feed(&[byte]);
        }
        assert!(dec.has_received());
        assert_eq!(dec.available(), 303);
        let mut head_buf = [0_u8; 2];
        assert_eq!(dec.read(&mut head_buf), 2);
        assert_eq!(&head_buf, b"ab");
        assert_eq!(
            drain_decoder(&mut dec),
            [b"c".as_slice(), &[b'z'; 300]].concat()
        );

        let mut frag = WsFrameDecoder::new();
        frag.feed(&server_frame(0x02, b"one "));
        frag.feed(&server_frame(0x89, b"hi"));
        frag.feed(&server_frame(0x80, b"two"));
        assert_eq!(drain_decoder(&mut frag), b"one two");
        assert_eq!(frag.take_pongs(), vec![b"hi".to_vec()]);

        let mut text = WsFrameDecoder::new();
        text.feed(&server_frame(0x81, b"text"));
        assert!(text.is_failed());

        let mut masked = WsFrameDecoder::new();
        masked.feed(&[0x82, 0x81, 1, 2, 3, 4, 5]);
        assert!(masked.is_failed());
    }

    #[test]
    fn route_table_cooldown_backoff_probe_and_stall_ladders_match_spec() {
        let table = WsRouteTable::new();
        let key = WsKey::new(
            DcId::try_new(2).expect("dc2"),
            DcCluster::Media,
            Environment::Prod,
        );
        let mut now = 1_000_000_i64;

        let d = table.decide(key, WsTransportMode::Auto, now);
        assert!(d.use_tcp && d.use_ws && d.ws_delay_ms == 0);
        assert_eq!(
            table.succeeded(key, RouteTransport::Direct, now, TcpProbeOffered::No),
            WsRoute::Unknown
        );
        let d = table.decide(key, WsTransportMode::Auto, now);
        assert!(d.use_tcp && d.use_ws && d.ws_delay_ms == WS_DIRECT_HEAD_START_MS);

        // Explicit refusal: 30m cooldown, WS still trails TCP.
        table.failed(key, WsRejectKind::Refused, now);
        let d = table.decide(key, WsTransportMode::Auto, now + 30 * MINUTE_MS - 1);
        assert!(d.use_tcp && d.use_ws && d.ws_delay_ms == WS_DIRECT_HEAD_START_MS);
        table.reset();
        assert_eq!(table.snapshot().len(), 0);
        table.failed(key, WsRejectKind::Refused, now);
        let d = table.decide(key, WsTransportMode::Auto, now + 30 * MINUTE_MS);
        assert!(d.use_tcp && d.use_ws && d.ws_delay_ms == 0);

        // Exponential network backoff: 30s, 60s, 120s, 240s, 480s, 900s, 900s.
        table.reset();
        for secs in [30_i64, 60, 120, 240, 480, 900, 900] {
            table.failed(key, WsRejectKind::Network, now);
            assert_eq!(
                table.snapshot()[0].1.ws_cooldown_until_ms,
                now + secs * 1_000
            );
        }

        // WS wins -> direct re-probe ladder 5m -> 10m -> 20m -> 40m -> 60m.
        table.reset();
        table.succeeded(key, RouteTransport::WebSocket, now, TcpProbeOffered::No);
        assert!(
            !table
                .decide(key, WsTransportMode::Auto, now + 5 * MINUTE_MS - 1)
                .use_tcp
        );
        assert!(
            table
                .decide(key, WsTransportMode::Auto, now + 5 * MINUTE_MS)
                .use_tcp
        );
        for mins in [10_i64, 20, 40, 60, 60] {
            now += 5 * MINUTE_MS;
            table.succeeded(key, RouteTransport::WebSocket, now, TcpProbeOffered::Yes);
            let st = table.snapshot()[0].1;
            assert_eq!(st.direct_probe_step_ms, mins * MINUTE_MS);
            assert_eq!(st.direct_probe_at_ms, now + mins * MINUTE_MS);
        }

        // Repeated TCP stalls: 2m -> 4m -> 8m -> 16m -> 30m -> 30m.
        table.reset();
        table.succeeded(key, RouteTransport::Direct, now, TcpProbeOffered::No);
        assert_eq!(
            table.stalled(key, RouteTransport::Direct, now),
            WsRoute::Direct
        );
        assert!(
            !table
                .decide(key, WsTransportMode::Auto, now + WS_TCP_STALL_BASE_MS - 1)
                .use_tcp
        );
        let mut at = now + WS_TCP_STALL_BASE_MS;
        for mins in [4_i64, 8, 16, 30, 30] {
            table.stalled(key, RouteTransport::Direct, at);
            assert_eq!(
                table.snapshot()[0].1.tcp_stall_until_ms,
                at + mins * MINUTE_MS
            );
            at += mins * MINUTE_MS;
        }
    }

    #[test]
    fn round_and_log_ring_enforce_invariants() {
        let mut round = WsRound::default();
        round.add();
        round.add();
        assert_eq!(round.ended(WsFailure::Network), WsFailure::None);
        assert_eq!(round.ended(WsFailure::Refused), WsFailure::Refused);

        round.add();
        round.add();
        assert_eq!(round.ended(WsFailure::Refused), WsFailure::None);
        assert_eq!(round.ended(WsFailure::Worked), WsFailure::None);

        let log = WsLog::new();
        for idx in 0..250 {
            log.add(format!("entry-{idx}"));
        }
        let lines = log.lines();
        assert_eq!(lines.len(), WS_LOG_CAPACITY);
        assert_eq!(lines.first().map(String::as_str), Some("entry-50"));
        assert_eq!(lines.last().map(String::as_str), Some("entry-249"));
        assert_eq!(log.revision(), 250);
    }

    #[tokio::test]
    async fn loopback_websocket_negotiates_binary_protocol_and_echoes_frames() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback ws listener");
        let addr = listener.local_addr().expect("local addr");

        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.expect("accept client");
            let mut ws = tokio_tungstenite::accept_hdr_async(
                tcp,
                |req: &Request, mut resp: Response| -> Result<Response, ErrorResponse> {
                    let proto = req
                        .headers()
                        .get("sec-websocket-protocol")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert_eq!(
                        proto, WS_SUBPROTOCOL,
                        "client must advertise binary protocol"
                    );
                    resp.headers_mut().insert(
                        "sec-websocket-protocol",
                        http::HeaderValue::from_static(WS_SUBPROTOCOL),
                    );
                    Ok(resp)
                },
            )
            .await
            .expect("server handshake");

            while let Some(Ok(msg)) = ws.next().await {
                if let Message::Binary(data) = msg {
                    ws.send(Message::Binary(data))
                        .await
                        .expect("echo binary frame");
                    break;
                }
            }
        });

        let key = WsKey::new(DcId::DC1, DcCluster::Main, Environment::Prod);
        let mut client = WsMtprotoStream::connect_loopback_plain(addr, "/apiws", key)
            .await
            .expect("loopback connect");
        client
            .send_binary(b"\xef\x01\x02\x03\x04")
            .await
            .expect("send binary frame");
        let echoed = client
            .recv_binary()
            .await
            .expect("recv binary")
            .expect("some frame");
        assert_eq!(echoed.as_ref(), b"\xef\x01\x02\x03\x04");
        client.close().await.expect("close cleanly");
        server.await.expect("server join");
    }
}
