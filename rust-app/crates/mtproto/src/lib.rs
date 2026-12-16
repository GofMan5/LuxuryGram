//! Pure-Rust `MTProto` Layer 233, WebSocket `MTProto`, and proxy adapter for `LuxuryGram`.
//!
//! Enforces `#![forbid(unsafe_code)]`, disables `grammers-session` SQLite/C FFI (`libsql`), and
//! implements [`luxurygram_domain::ports::TransportPort`] via [`LuxuryMtprotoAdapter`].

#![forbid(unsafe_code)]

use std::io;

use luxurygram_domain::DomainError;
use thiserror::Error;

pub mod client;
mod client_ops;
pub mod config;
mod dc_topology;
mod device_identity;
pub mod media_ops;
pub mod proxy;
mod session_vault_codec;
pub mod updates_pump;
pub mod vmess_vless;
pub mod ws_transport;

pub use client::{
    LuxuryMtprotoAdapter, MediaTransferPlan, MtprotoRpcAction, QrLoginOutcome, SendMessageOptions,
    VaultBackedSession, ViewCountMode, build_export_login_token_request,
    build_get_messages_views_request, build_send_message_request, classify_rpc_error,
    decode_login_token_response, map_tl_message_to_domain, utf16_range_to_utf8_bytes,
};
pub use config::{
    ApiCredentials, BOOSTED_UPLOAD_THRESHOLD_BYTES, DOWNLOAD_CHUNK_BYTES, DcEndpoint, Environment,
    IpProtocolFamily, LUXURY_PRODUCT_NAME, LUXURY_PRODUCT_VERSION, MTPROTO_PORT, MtprotoConfig,
    OPEN_DESKTOP_API_HASH, OPEN_DESKTOP_API_ID, SpeedBoostMode, TransferTuning,
    UPLOAD_MAX_CHUNK_BYTES, UPLOAD_MIN_CHUNK_BYTES, UPSTREAM_APP_VERSION, builtin_dc_endpoints,
    builtin_dc_ipv4, builtin_dc_ipv6, is_supported_dc, select_dc_ip,
};
pub use media_ops::extract_media_meta;
pub use proxy::{
    FAKE_TLS_MAX_PART_BYTES, FakeTlsClientHello, MtprotoSecret, ObfuscatedProtocolTag,
    ObfuscatedStreamCipher, PROXY_CHECK_TIMEOUT, ProxyProbeResult, WEB_PROXY_LINK_SECRET_MARKER,
    WebProxyEndpoint, build_fake_tls_client_hello, build_http_connect_request, connect_http_tunnel,
    connect_socks5_tunnel, decode_fake_tls_app_records, encode_fake_tls_app_records,
    format_proxy_url, format_redacted_proxy, hmac_sha256, is_valid_obfuscated_nonce,
    parse_http_connect_response, parse_mtproto_secret, probe_proxy_rtt_ms, resolve_host_addr,
    select_account_for_proxy_probe, validate_proxy_config, verify_fake_tls_server_hello,
};
pub use updates_pump::map_tl_update_to_domain;
pub use vmess_vless::{
    BridgeUpstream, LoopbackBridgeHandle, VlessEndpoint, VmessEndpoint, parse_vless_uri,
    parse_vmess_uri, resolve_bridge_upstream, start_loopback_proxy_bridge, validate_xray_proxy,
};
pub use ws_transport::{
    RoutePayloadState, RouteTransport, TcpProbeOffered, WS_DIRECT_HEAD_START_MS,
    WS_DIRECT_PROBE_FIRST_MS, WS_DIRECT_PROBE_MAX_MS, WS_FAIL_BACKOFF_BASE_MS,
    WS_FAIL_BACKOFF_MAX_MS, WS_HANDSHAKE_TIMEOUT_MS, WS_LOG_CAPACITY, WS_MAX_FRAME_BYTES,
    WS_MAX_HEAD_BYTES, WS_PING_INTERVAL_MS, WS_PINNED_FRONT_IP, WS_PONG_TIMEOUT_MS, WS_PORT,
    WS_REFUSED_COOLDOWN_MS, WS_SUBPROTOCOL, WS_TCP_STALL_BASE_MS, WS_TCP_STALL_MAX_MS, WsDecision,
    WsFailure, WsFrameDecoder, WsGateContext, WsHandshakeResult, WsHandshakeStatus, WsKey, WsLog,
    WsMtprotoStream, WsOpcode, WsRejectKind, WsRound, WsRoute, WsRouteState, WsRouteTable,
    build_ws_http_request, ensure_rustls_ring_provider, probe_ws_dc_rtt_ms, ws_allowed,
    ws_candidate_ips, ws_counts_as_route_failure, ws_dc_supported, ws_default_ip,
    ws_derive_accept_key, ws_encode_frame, ws_host, ws_idle_ping_due, ws_parse_upgrade_response,
    ws_path, ws_ping_due, ws_pong_timed_out, ws_upgrade_request,
};

/// Typed infrastructure errors emitted by the `MTProto`, WebSocket, and proxy adapter layer.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum MtprotoError {
    /// Required Telegram `TDESKTOP_API_ID` / `TDESKTOP_API_HASH` credentials were not supplied.
    #[error("missing Telegram API credentials (`TDESKTOP_API_ID` and `TDESKTOP_API_HASH`)")]
    MissingCredentials,

    /// Injected Telegram API credentials failed format/range checks.
    #[error("invalid Telegram API credentials")]
    InvalidCredentials,

    /// Account was explicitly powered off (`feat/network-speed-poweroff`).
    #[error("account turned off")]
    AccountPoweredOff,

    /// `ReceiveOnlyMode` is active and blocked an outgoing write/status request.
    #[error("ReceiveOnlyMode blocked outgoing request")]
    ReceiveOnlyBlocked,

    /// Malformed or unsupported proxy settings, URL, secret, or HTTP response.
    #[error("invalid proxy configuration: {reason}")]
    InvalidProxy {
        /// Diagnostic reason without secret material.
        reason: &'static str,
    },

    /// WebSocket `MTProto` upgrade, TLS, or RFC 6455 framing failure.
    #[error("websocket MTProto error: {0}")]
    WebSocketHandshake(String),

    /// SOCKS5 handshake or authentication error.
    #[error("socks5 proxy error: {0}")]
    Socks5(String),

    /// DNS lookup error via `hickory-resolver`.
    #[error("dns resolution error: {0}")]
    Dns(String),

    /// Symmetric/HMAC/CSPRNG cryptographic failure.
    #[error("crypto error: {0}")]
    Crypto(&'static str),

    /// Network operation exceeded its configured deadline.
    #[error("{operation} timed out")]
    Timeout {
        /// Operation label.
        operation: &'static str,
    },

    /// Telegram API returned `FLOOD_WAIT_N`, `FLOOD_PREMIUM_WAIT_N`, or `SLOWMODE_WAIT_N`.
    #[error("Telegram rate limit wait: {seconds}s")]
    FloodWait {
        /// Wait duration in seconds reported by server.
        seconds: u32,
    },

    /// Telegram RPC error returned by `grammers`.
    #[error("Telegram RPC error {code}: {name}")]
    Rpc {
        /// Numeric status code.
        code: i32,
        /// Screaming-snake error name.
        name: String,
    },

    /// Transport or invocation error reported by `grammers`.
    #[error("transport invocation failed: {0}")]
    Transport(String),

    /// Feature or path not supported in the requested transport mode.
    #[error("unsupported transport operation: {reason}")]
    Unsupported {
        /// Diagnostic reason.
        reason: &'static str,
    },

    /// Local session serialization or vault persistence error.
    #[error("session storage error: {0}")]
    Session(String),

    /// Underlying socket or I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

impl From<MtprotoError> for DomainError {
    fn from(err: MtprotoError) -> Self {
        match err {
            MtprotoError::InvalidProxy { reason } => Self::InvalidProxy { reason },
            MtprotoError::MissingCredentials => Self::Unsupported {
                reason: "Telegram API credentials are required",
            },
            MtprotoError::InvalidCredentials => Self::Unsupported {
                reason: "invalid Telegram API credentials",
            },
            MtprotoError::AccountPoweredOff => Self::Unsupported {
                reason: "Account turned off",
            },
            MtprotoError::ReceiveOnlyBlocked => Self::Unsupported {
                reason: "ReceiveOnlyMode blocked outgoing request",
            },
            MtprotoError::Unsupported { reason } => Self::Unsupported { reason },
            MtprotoError::FloodWait { seconds } => Self::Protocol {
                code: 420,
                name: format!("FLOOD_WAIT_{seconds}"),
            },
            MtprotoError::Timeout { operation } => Self::Transport {
                reason: format!("{operation} timed out"),
            },
            MtprotoError::WebSocketHandshake(msg) => Self::Transport {
                reason: format!("WebSocket MTProto error: {msg}"),
            },
            MtprotoError::Socks5(msg) => Self::Transport {
                reason: format!("SOCKS5 proxy error: {msg}"),
            },
            MtprotoError::Dns(msg) => Self::Transport {
                reason: format!("DNS lookup error: {msg}"),
            },
            MtprotoError::Rpc { code, name } => Self::Protocol { code, name },
            MtprotoError::Session(msg) => Self::Transport {
                reason: format!("Session error: {msg}"),
            },
            MtprotoError::Crypto(msg) => Self::Transport {
                reason: format!("Crypto error: {msg}"),
            },
            MtprotoError::Transport(reason) => Self::Transport { reason },
            MtprotoError::Io(err) => Self::Transport {
                reason: format!("Network I/O error: {err}"),
            },
        }
    }
}
