//! Proxy transports (`SOCKS5`, `HTTP CONNECT`, `MTProto` `dd`/`ee`, `Web`), framing, and probes.

use core::fmt;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use aes::Aes256;
use aes::cipher::{Array, BlockCipherEncrypt, KeyInit};
use compact_str::CompactString;
use hickory_resolver::Resolver;
use luxurygram_domain::{
    AccountId, AccountNetworkPower, DcId, ProxyAuth, ProxyConfig, ToggleState,
};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_socks::tcp::Socks5Stream;

use crate::MtprotoError;
use crate::config::{Environment, IpProtocolFamily, MTPROTO_PORT, select_dc_ip};

/// Timeout matching C++ `MTP::details::kCheckTimeout` (`20 s`).
pub const PROXY_CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// Maximum HTTP CONNECT response header size (`8 KiB`).
pub const HTTP_CONNECT_MAX_HEAD_BYTES: usize = 8_192;
/// `0x70` prefix marker used by `Web` proxy links carrying a non-empty base path.
pub const WEB_PROXY_LINK_SECRET_MARKER: u8 = 0x70;

/// Maximum TLS Application Data payload per `0xEE` fake-TLS client record.
pub const FAKE_TLS_MAX_PART_BYTES: usize = 2_878;
const FAKE_TLS_CLIENT_PREFIX: &[u8] = b"\x14\x03\x03\x00\x01\x01";
const FAKE_TLS_APP_HEADER: &[u8] = b"\x17\x03\x03";
const FAKE_TLS_SERVER_HELLO_PART1: &[u8] = b"\x16\x03\x03";
const FAKE_TLS_SERVER_HELLO_PART3: &[u8] = b"\x14\x03\x03\x00\x01\x01\x17\x03\x03";
const FAKE_TLS_SERVER_DIGEST_OFFSET: usize = 11;
const FAKE_TLS_DIGEST_LEN: usize = 32;
const FAKE_TLS_MAX_SERVER_HELLO_BYTES: usize = 65_536;

/// Obfuscated2 transport protocol selector embedded at `[56..60]` of the 64-byte init block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ObfuscatedProtocolTag {
    /// Abridged protocol (`0xEFEFEFEF`).
    Abridged,
    /// Intermediate protocol (`0xEEEEEEEE`).
    Intermediate,
    /// Padded Intermediate protocol required by `dd`/`ee` `MTProxy` (`0xDDDDDDDD`).
    PaddedIntermediate,
}

impl ObfuscatedProtocolTag {
    /// Returns the 4-byte wire tag inserted at bytes `[56..60]` of the obfuscated header.
    pub const fn to_bytes(self) -> [u8; 4] {
        match self {
            Self::Abridged => [0xEF, 0xEF, 0xEF, 0xEF],
            Self::Intermediate => [0xEE, 0xEE, 0xEE, 0xEE],
            Self::PaddedIntermediate => [0xDD, 0xDD, 0xDD, 0xDD],
        }
    }
}

/// Decoded Telegram `MTProto` proxy secret (`16`-byte plain, `17`-byte `dd`, `>= 21`-byte `ee`).
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MtprotoSecret {
    /// Legacy 16-byte secret (obfuscated2 without fake-TLS).
    Plain16 {
        /// 16-byte shared secret.
        key: [u8; 16],
    },
    /// `0xDD`-prefixed 17-byte secret enabling padded intermediate framing.
    PaddedIntermediateDd {
        /// 16-byte shared secret following `0xDD`.
        key: [u8; 16],
    },
    /// `0xEE`-prefixed >=21-byte secret enabling fake TLS 1.3 `ClientHello` disguise.
    FakeTlsEe {
        /// 16-byte HMAC & obfuscated2 shared secret following `0xEE`.
        key: [u8; 16],
        /// Cover SNI hostname (`secret[17..]`).
        sni_domain: CompactString,
    },
}

impl fmt::Debug for MtprotoSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plain16 { .. } => f
                .debug_struct("Plain16")
                .field("key", &"<redacted>")
                .finish(),
            Self::PaddedIntermediateDd { .. } => f
                .debug_struct("PaddedIntermediateDd")
                .field("key", &"<redacted>")
                .finish(),
            Self::FakeTlsEe { sni_domain, .. } => f
                .debug_struct("FakeTlsEe")
                .field("key", &"<redacted>")
                .field("sni_domain", sni_domain)
                .finish(),
        }
    }
}

impl MtprotoSecret {
    /// Extracts the 16-byte symmetric key slice common to all valid `MTProxy` secrets.
    pub const fn key_bytes(&self) -> &[u8; 16] {
        match self {
            Self::Plain16 { key }
            | Self::PaddedIntermediateDd { key }
            | Self::FakeTlsEe { key, .. } => key,
        }
    }

    /// Returns the preferred [`ObfuscatedProtocolTag`] mandated by this secret variant.
    pub const fn protocol_tag(&self) -> ObfuscatedProtocolTag {
        match self {
            Self::Plain16 { .. } => ObfuscatedProtocolTag::Intermediate,
            Self::PaddedIntermediateDd { .. } | Self::FakeTlsEe { .. } => {
                ObfuscatedProtocolTag::PaddedIntermediate
            }
        }
    }

    /// Encodes the secret back into canonical lowercase hexadecimal string form.
    pub fn to_hex(&self) -> CompactString {
        let mut raw = Vec::with_capacity(48);
        match self {
            Self::Plain16 { key } => raw.extend_from_slice(key),
            Self::PaddedIntermediateDd { key } => {
                raw.push(0xDD);
                raw.extend_from_slice(key);
            }
            Self::FakeTlsEe { key, sni_domain } => {
                raw.push(0xEE);
                raw.extend_from_slice(key);
                raw.extend_from_slice(sni_domain.as_bytes());
            }
        }
        encode_hex(&raw)
    }

    /// Returns the fake-TLS SNI cover domain when `self` is [`MtprotoSecret::FakeTlsEe`].
    pub fn sni_domain(&self) -> Option<&str> {
        match self {
            Self::FakeTlsEe { sni_domain, .. } => Some(sni_domain.as_str()),
            Self::Plain16 { .. } | Self::PaddedIntermediateDd { .. } => None,
        }
    }
}

/// Parses an `MTProto` proxy secret from hex (`32` / `34 dd..` / `>=42 ee..`) or base64url.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if `raw` is malformed, uses an unsupported prefix,
/// or carries an invalid `0xEE` fake-TLS domain.
pub fn parse_mtproto_secret(raw: &str) -> Result<MtprotoSecret, MtprotoError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MtprotoError::InvalidProxy {
            reason: "empty mtproto secret",
        });
    }

    let bytes = if trimmed.len() >= 32
        && trimmed.len() % 2 == 0
        && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
    {
        decode_hex(trimmed)?
    } else {
        let mut decoded = decode_base64url(trimmed)?;
        if decoded.len() >= 17 && decoded[0] == WEB_PROXY_LINK_SECRET_MARKER {
            decoded.remove(0);
        }
        decoded
    };

    classify_secret_bytes(&bytes)
}

fn classify_secret_bytes(bytes: &[u8]) -> Result<MtprotoSecret, MtprotoError> {
    if bytes.len() == 16 {
        let key: [u8; 16] = bytes.try_into().map_err(|_| MtprotoError::InvalidProxy {
            reason: "invalid 16-byte secret length",
        })?;
        return Ok(MtprotoSecret::Plain16 { key });
    }
    if bytes.len() == 17 && bytes[0] == 0xDD {
        let key: [u8; 16] = bytes[1..17]
            .try_into()
            .map_err(|_| MtprotoError::InvalidProxy {
                reason: "invalid dd secret key slice",
            })?;
        return Ok(MtprotoSecret::PaddedIntermediateDd { key });
    }
    if bytes.len() >= 21 && bytes[0] == 0xEE {
        let key: [u8; 16] = bytes[1..17]
            .try_into()
            .map_err(|_| MtprotoError::InvalidProxy {
                reason: "invalid ee secret key slice",
            })?;
        let domain_raw =
            std::str::from_utf8(&bytes[17..]).map_err(|_| MtprotoError::InvalidProxy {
                reason: "ee fake-TLS domain must be UTF-8/ASCII",
            })?;
        let domain = domain_raw.trim();
        if domain.is_empty()
            || domain.contains(char::is_whitespace)
            || domain.contains('/')
            || !domain.is_ascii()
        {
            return Err(MtprotoError::InvalidProxy {
                reason: "ee fake-TLS domain contains invalid hostname characters",
            });
        }
        return Ok(MtprotoSecret::FakeTlsEe {
            key,
            sni_domain: CompactString::from(domain),
        });
    }

    Err(MtprotoError::InvalidProxy {
        reason: "mtproto secret must be 16 bytes, 17-byte dd, or >=21-byte ee",
    })
}

/// Validates a domain [`ProxyConfig`] including deep parsing of `MTProto` / `Web` fields.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if validation fails.
pub fn validate_proxy_config(proxy: &ProxyConfig) -> Result<(), MtprotoError> {
    proxy.validate().map_err(|_| MtprotoError::InvalidProxy {
        reason: "proxy host, port, or secret failed domain validation",
    })?;
    match proxy {
        ProxyConfig::Mtproto { secret_hex, .. } => {
            let _ = parse_mtproto_secret(secret_hex)?;
            Ok(())
        }
        ProxyConfig::Web { .. } => {
            let _ = WebProxyEndpoint::from_config(proxy)?;
            Ok(())
        }
        ProxyConfig::Vmess { .. } | ProxyConfig::Vless { .. } => {
            crate::vmess_vless::validate_xray_proxy(proxy)
        }
        _ => Ok(()),
    }
}

/// Formats a connection URL for `Socks5`, `Http`, `Mtproto` (`tg://proxy`), or `Web` (`https://`).
pub fn format_proxy_url(proxy: &ProxyConfig) -> Option<String> {
    match proxy {
        ProxyConfig::Socks5 { host, port, auth } => {
            Some(format_auth_url("socks5", host, *port, auth.as_ref()))
        }
        ProxyConfig::Http { host, port, auth } => {
            Some(format_auth_url("http", host, *port, auth.as_ref()))
        }
        ProxyConfig::Mtproto {
            host,
            port,
            secret_hex,
        } => Some(format!(
            "tg://proxy?server={host}&port={port}&secret={secret_hex}"
        )),
        ProxyConfig::Web {
            web_address,
            port,
            web_base_path,
        } => {
            let trimmed_path = web_base_path.trim_matches('/');
            if trimmed_path.is_empty() {
                if *port == 443 {
                    Some(format!("https://{web_address}"))
                } else {
                    Some(format!("https://{web_address}:{port}"))
                }
            } else if *port == 443 {
                Some(format!("https://{web_address}/{trimmed_path}"))
            } else {
                Some(format!("https://{web_address}:{port}/{trimmed_path}"))
            }
        }
        _ => None,
    }
}

fn format_auth_url(scheme: &str, host: &str, port: u16, auth: Option<&ProxyAuth>) -> String {
    match auth {
        Some(creds) if !creds.username.is_empty() => {
            format!(
                "{scheme}://{}:{}@{host}:{port}",
                creds.username, creds.password
            )
        }
        _ => format!("{scheme}://{host}:{port}"),
    }
}

/// Formats a secret-safe proxy summary suitable for diagnostics and UI logs.
pub fn format_redacted_proxy(proxy: &ProxyConfig) -> CompactString {
    match proxy {
        ProxyConfig::Disabled => CompactString::const_new("direct"),
        ProxyConfig::System => CompactString::const_new("system-proxy"),
        ProxyConfig::Socks5 { host, port, auth } => {
            let tag = if auth.is_some() { "auth@" } else { "" };
            CompactString::from(format!("socks5://{tag}{host}:{port}"))
        }
        ProxyConfig::Http { host, port, auth } => {
            let tag = if auth.is_some() { "auth@" } else { "" };
            CompactString::from(format!("http://{tag}{host}:{port}"))
        }
        ProxyConfig::Mtproto { host, port, .. } => {
            CompactString::from(format!("mtproto://<redacted>@{host}:{port}"))
        }
        ProxyConfig::Web {
            web_address,
            port,
            web_base_path,
        } => {
            let trimmed = web_base_path.trim_matches('/');
            if trimmed.is_empty() {
                CompactString::from(format!("web://{web_address}:{port}"))
            } else {
                CompactString::from(format!("web://{web_address}:{port}/{trimmed}"))
            }
        }
        ProxyConfig::Vmess { host, port, .. } => {
            CompactString::from(format!("vmess://<redacted>@{host}:{port}"))
        }
        ProxyConfig::Vless { host, port, .. } => {
            CompactString::from(format!("vless://<redacted>@{host}:{port}"))
        }
        _ => CompactString::const_new("unknown-proxy"),
    }
}

/// Validated Telegram Web Proxy endpoint (`mtproto_proxy_data.cpp` parity).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebProxyEndpoint {
    /// Normalized host name without scheme.
    pub host: CompactString,
    /// HTTPS port (standard `443`).
    pub port: u16,
    /// Normalized prefix segments without leading/trailing `/`.
    pub base_path: CompactString,
}

impl WebProxyEndpoint {
    /// Validates and builds [`WebProxyEndpoint`] from [`ProxyConfig::Web`].
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::InvalidProxy`] if `proxy` is not `Web`, port is not `443`, host is
    /// invalid, or `base_path` contains invalid/dot path segments.
    pub fn from_config(proxy: &ProxyConfig) -> Result<Self, MtprotoError> {
        let ProxyConfig::Web {
            web_address,
            port,
            web_base_path,
        } = proxy
        else {
            return Err(MtprotoError::InvalidProxy {
                reason: "expected Web proxy configuration",
            });
        };

        let host_trimmed = web_address
            .trim()
            .strip_prefix("https://")
            .unwrap_or(web_address.trim())
            .trim_end_matches('/');
        if host_trimmed.is_empty() || host_trimmed.contains("://") || *port != 443 {
            return Err(MtprotoError::InvalidProxy {
                reason: "web proxy requires https hostname without scheme and port 443",
            });
        }

        let normalized_path = normalize_web_proxy_base_path(web_base_path)?;
        Ok(Self {
            host: CompactString::from(host_trimmed),
            port: *port,
            base_path: CompactString::from(normalized_path),
        })
    }

    /// Computes the Web Proxy bridge context string bound to `(host, base_path)`.
    pub fn bridge_capability_context(&self) -> Vec<u8> {
        if self.base_path.is_empty() {
            format!("tdesktop-web-proxy-bridge-v1\n{}", self.host).into_bytes()
        } else {
            format!(
                "tdesktop-web-proxy-bridge-v2\n{}\n{}",
                self.host, self.base_path
            )
            .into_bytes()
        }
    }
}

fn normalize_web_proxy_base_path(raw: &str) -> Result<String, MtprotoError> {
    let trimmed = raw.trim().trim_start_matches('/').trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 128 {
        return Err(MtprotoError::InvalidProxy {
            reason: "web proxy base path exceeds 128 bytes",
        });
    }
    let mut segment_start = true;
    for ch in trimmed.chars() {
        if ch == '/' {
            if segment_start {
                return Err(MtprotoError::InvalidProxy {
                    reason: "web proxy base path contains empty segment",
                });
            }
            segment_start = true;
            continue;
        }
        let valid_first = ch.is_ascii_alphanumeric();
        let valid_cont = valid_first || ((ch == '-' || ch == '_') && !segment_start);
        if !valid_cont {
            return Err(MtprotoError::InvalidProxy {
                reason: "web proxy base path contains forbidden character",
            });
        }
        segment_start = false;
    }
    if segment_start {
        return Err(MtprotoError::InvalidProxy {
            reason: "web proxy base path cannot end with slash",
        });
    }
    Ok(trimmed.to_owned())
}

/// Formats an HTTP `CONNECT` tunnel request, adding `Proxy-Authorization: Basic` when provided.
pub fn build_http_connect_request(
    target_host: &str,
    target_port: u16,
    auth: Option<&ProxyAuth>,
) -> String {
    let mut out = format!(
        "CONNECT {target_host}:{target_port} HTTP/1.1\r\n\
         Host: {target_host}:{target_port}\r\n\
         Proxy-Connection: keep-alive\r\n"
    );
    if let Some(creds) = auth
        && (!creds.username.is_empty() || !creds.password.is_empty())
    {
        let raw = format!("{}:{}", creds.username, creds.password);
        let encoded = encode_base64_standard(raw.as_bytes());
        out.push_str("Proxy-Authorization: Basic ");
        out.push_str(&encoded);
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    out
}

/// Validates an HTTP `CONNECT` proxy response header block and returns consumed header bytes.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] for malformed/oversized/non-2xx responses, or `Ok(0)`
/// when more bytes are needed before `\r\n\r\n`.
pub fn parse_http_connect_response(head: &[u8]) -> Result<usize, MtprotoError> {
    let text = String::from_utf8_lossy(head);
    let Some(end) = text.find("\r\n\r\n") else {
        if head.len() >= HTTP_CONNECT_MAX_HEAD_BYTES {
            return Err(MtprotoError::InvalidProxy {
                reason: "HTTP CONNECT response headers exceeded 8 KiB",
            });
        }
        return Ok(0);
    };
    let consumed = end + 4;
    if consumed > HTTP_CONNECT_MAX_HEAD_BYTES {
        return Err(MtprotoError::InvalidProxy {
            reason: "HTTP CONNECT response headers exceeded 8 KiB",
        });
    }
    let status_line = text[..end].split("\r\n").next().unwrap_or("");
    let code = status_line.split(' ').nth(1).unwrap_or("");
    if !status_line.starts_with("HTTP/1.") || !code.starts_with('2') || code.len() != 3 {
        return Err(MtprotoError::InvalidProxy {
            reason: "HTTP CONNECT proxy rejected tunnel",
        });
    }
    Ok(consumed)
}

/// Pure-Rust AES-256-CTR bidirectional stream cipher matching Telegram `obfuscated2`.
pub struct ObfuscatedStreamCipher {
    tx: Aes256Ctr128Be,
    rx: Aes256Ctr128Be,
}

impl fmt::Debug for ObfuscatedStreamCipher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObfuscatedStreamCipher")
            .field("tx", &"<aes-256-ctr>")
            .field("rx", &"<aes-256-ctr>")
            .finish()
    }
}

struct Aes256Ctr128Be {
    cipher: Aes256,
    counter: u128,
    keystream: [u8; 16],
    offset: usize,
}

impl Aes256Ctr128Be {
    fn new(key: &[u8; 32], iv: &[u8; 16]) -> Self {
        let cipher = Aes256::new(&Array::from(*key));
        Self {
            cipher,
            counter: u128::from_be_bytes(*iv),
            keystream: [0_u8; 16],
            offset: 16,
        }
    }

    fn apply_keystream(&mut self, buf: &mut [u8]) {
        for byte in buf {
            if self.offset >= 16 {
                let mut block = Array::from(self.counter.to_be_bytes());
                self.cipher.encrypt_block(&mut block);
                self.keystream = block.into();
                self.counter = self.counter.wrapping_add(1);
                self.offset = 0;
            }
            *byte ^= self.keystream[self.offset];
            self.offset += 1;
        }
    }
}

impl ObfuscatedStreamCipher {
    /// Generates a fresh 64-byte `obfuscated2` header satisfying Telegram's nonce rules.
    ///
    /// When `secret_key` is `Some`, derives `tx = SHA256(init[8..40] || secret)` and
    /// `rx = SHA256(init_rev[8..40] || secret)` matching `MTProxy` `dd`/`ee` framing.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::Crypto`] if OS CSPRNG generation fails.
    pub fn generate(
        tag: ObfuscatedProtocolTag,
        secret_key: Option<&[u8; 16]>,
    ) -> Result<(Self, [u8; 64]), MtprotoError> {
        let provider = crate::ws_transport::ring_provider();
        let mut init = [0_u8; 64];
        loop {
            provider.secure_random.fill(&mut init).map_err(|_| {
                MtprotoError::Crypto("OS CSPRNG failed generating obfuscated2 nonce")
            })?;
            if is_valid_obfuscated_nonce(&init) {
                break;
            }
        }
        init[56..60].copy_from_slice(&tag.to_bytes());
        let mut cipher = Self::from_init_bytes(&init, secret_key)?;
        let mut encrypted_init = init;
        cipher.encrypt(&mut encrypted_init);
        init[56..64].copy_from_slice(&encrypted_init[56..64]);
        Ok((cipher, init))
    }

    /// Initializes [`ObfuscatedStreamCipher`] deterministically from an existing 64-byte header.
    ///
    /// # Errors
    ///
    /// Currently infallible once lengths match fixed array bounds, returning `Result` for symmetry.
    pub fn from_init_bytes(
        init: &[u8; 64],
        secret_key: Option<&[u8; 16]>,
    ) -> Result<Self, MtprotoError> {
        let mut init_rev = [0_u8; 64];
        for (idx, &b) in init.iter().rev().enumerate() {
            init_rev[idx] = b;
        }

        let (tx_key, rx_key) = if let Some(secret) = secret_key {
            let mut h_tx = Sha256::new();
            h_tx.update(&init[8..40]);
            h_tx.update(secret);
            let tx_digest: [u8; 32] = h_tx.finalize().into();

            let mut h_rx = Sha256::new();
            h_rx.update(&init_rev[8..40]);
            h_rx.update(secret);
            let rx_digest: [u8; 32] = h_rx.finalize().into();
            (tx_digest, rx_digest)
        } else {
            let tx_raw: [u8; 32] = init[8..40]
                .try_into()
                .map_err(|_| MtprotoError::Crypto("tx key slice"))?;
            let rx_raw: [u8; 32] = init_rev[8..40]
                .try_into()
                .map_err(|_| MtprotoError::Crypto("rx key slice"))?;
            (tx_raw, rx_raw)
        };

        let tx_iv: [u8; 16] = init[40..56]
            .try_into()
            .map_err(|_| MtprotoError::Crypto("tx iv slice"))?;
        let rx_iv: [u8; 16] = init_rev[40..56]
            .try_into()
            .map_err(|_| MtprotoError::Crypto("rx iv slice"))?;

        Ok(Self {
            tx: Aes256Ctr128Be::new(&tx_key, &tx_iv),
            rx: Aes256Ctr128Be::new(&rx_key, &rx_iv),
        })
    }

    /// Encrypts outgoing transport bytes in-place.
    pub fn encrypt(&mut self, buf: &mut [u8]) {
        self.tx.apply_keystream(buf);
    }

    /// Decrypts incoming transport bytes in-place.
    pub fn decrypt(&mut self, buf: &mut [u8]) {
        self.rx.apply_keystream(buf);
    }
}

/// Validates that the first 8 bytes of a 64-byte obfuscated2 header avoid forbidden HTTP/TLS tags.
pub fn is_valid_obfuscated_nonce(nonce: &[u8; 64]) -> bool {
    const FORBIDDEN_FIRST_4: [[u8; 4]; 7] = [
        *b"HEAD",
        *b"POST",
        *b"GET ",
        *b"OPTI",
        [0x16, 0x03, 0x01, 0x02],
        [0xDD, 0xDD, 0xDD, 0xDD],
        [0xEE, 0xEE, 0xEE, 0xEE],
    ];
    nonce[0] != 0xEF
        && nonce[4..8] != [0, 0, 0, 0]
        && !FORBIDDEN_FIRST_4.iter().any(|word| word == &nonce[..4])
}

/// Pure-Rust RFC 2104 `HMAC-SHA256` authentication helper used by `0xEE` fake-TLS proxies.
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut padded_key = [0_u8; 64];
    if key.len() > 64 {
        let digest: [u8; 32] = Sha256::digest(key).into();
        padded_key[..32].copy_from_slice(&digest);
    } else {
        padded_key[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36_u8; 64];
    let mut opad = [0x5C_u8; 64];
    for idx in 0..64 {
        ipad[idx] ^= padded_key[idx];
        opad[idx] ^= padded_key[idx];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_digest: [u8; 32] = inner.finalize().into();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    outer.finalize().into()
}

/// Generated fake-TLS 1.3 `ClientHello` packet and its 32-byte digest for `ServerHello` validation.
#[derive(Clone, PartialEq, Eq)]
pub struct FakeTlsClientHello {
    /// Complete TLS record bytes ready to send immediately upon TCP connect.
    pub packet: Vec<u8>,
    /// 32-byte `ClientHello` random digest (`HMAC-SHA256(key, zeroed_hello) ^ unix_secs`).
    pub digest: [u8; 32],
}

impl fmt::Debug for FakeTlsClientHello {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeTlsClientHello")
            .field("packet_len", &self.packet.len())
            .field("digest", &"<redacted>")
            .finish()
    }
}

fn build_fake_tls_extensions(
    domain: &str,
    grease0: u8,
    grease1: u8,
    key_ticket: &[u8; 16],
    x25519_pub: &[u8; 32],
) -> Result<Vec<u8>, MtprotoError> {
    let mut ext = Vec::with_capacity(256);
    ext.extend_from_slice(&[grease1, grease1, 0x00, 0x00]);

    let domain_len = u16::try_from(domain.len()).map_err(|_| MtprotoError::InvalidProxy {
        reason: "domain length overflow",
    })?;
    let sni_list_len = domain_len + 3;
    let sni_ext_len = sni_list_len + 2;
    ext.extend_from_slice(&[0x00, 0x00]);
    ext.extend_from_slice(&sni_ext_len.to_be_bytes());
    ext.extend_from_slice(&sni_list_len.to_be_bytes());
    ext.push(0x00);
    ext.extend_from_slice(&domain_len.to_be_bytes());
    ext.extend_from_slice(domain.as_bytes());

    ext.extend_from_slice(&[0x00, 0x17, 0x00, 0x00]);
    ext.extend_from_slice(&[0xFF, 0x01, 0x00, 0x01, 0x00]);
    ext.extend_from_slice(&[
        0x00, 0x0A, 0x00, 0x0A, 0x00, 0x08, grease0, grease0, 0x00, 0x1D, 0x00, 0x17, 0x00, 0x18,
    ]);
    ext.extend_from_slice(&[0x00, 0x0B, 0x00, 0x02, 0x01, 0x00]);
    ext.extend_from_slice(&[0x00, 0x23, 0x00, 0x10]);
    ext.extend_from_slice(key_ticket);
    ext.extend_from_slice(&[
        0x00, 0x10, 0x00, 0x0E, 0x00, 0x0C, 0x02, b'h', b'2', 0x08, b'h', b't', b't', b'p', b'/',
        b'1', b'.', b'1',
    ]);
    ext.extend_from_slice(&[0x00, 0x2B, 0x00, 0x05, 0x04, 0x03, 0x04, 0x03, 0x03]);
    ext.extend_from_slice(&[0x00, 0x2D, 0x00, 0x02, 0x01, 0x01]);
    ext.extend_from_slice(&[0x00, 0x33, 0x00, 0x26, 0x00, 0x24, 0x00, 0x1D, 0x00, 0x20]);
    ext.extend_from_slice(x25519_pub);

    let base_body_len = 2 + 32 + 1 + 32 + 2 + 30 + 2 + 2 + ext.len();
    let total_without_pad = 5 + 4 + base_body_len;
    if total_without_pad + 4 < 517 {
        let pad_len = 517 - total_without_pad - 4;
        let pad_u16 = u16::try_from(pad_len).map_err(|_| MtprotoError::Crypto("pad length"))?;
        ext.extend_from_slice(&[0x00, 0x15]);
        ext.extend_from_slice(&pad_u16.to_be_bytes());
        ext.resize(ext.len() + pad_len, 0_u8);
    }
    Ok(ext)
}

/// Builds an `0xEE` fake-TLS `ClientHello` carrying SNI `domain` and HMAC timestamp binding.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if `domain` is empty/too long, or
/// [`MtprotoError::Crypto`] if OS randomness fails.
pub fn build_fake_tls_client_hello(
    key: &[u8; 16],
    domain: &str,
    unix_secs: i32,
) -> Result<FakeTlsClientHello, MtprotoError> {
    if domain.is_empty() || domain.len() > 253 || !domain.is_ascii() {
        return Err(MtprotoError::InvalidProxy {
            reason: "fake-TLS SNI domain must be 1..=253 ASCII characters",
        });
    }

    let provider = crate::ws_transport::ring_provider();
    let mut session_id = [0_u8; 32];
    let mut x25519_pub = [0_u8; 32];
    let mut key_ticket = [0_u8; 16];
    let mut grease_bytes = [0_u8; 4];
    provider
        .secure_random
        .fill(&mut session_id)
        .map_err(|_| MtprotoError::Crypto("random session id"))?;
    provider
        .secure_random
        .fill(&mut x25519_pub)
        .map_err(|_| MtprotoError::Crypto("random key share"))?;
    provider
        .secure_random
        .fill(&mut key_ticket)
        .map_err(|_| MtprotoError::Crypto("random ticket"))?;
    provider
        .secure_random
        .fill(&mut grease_bytes)
        .map_err(|_| MtprotoError::Crypto("random grease"))?;

    let grease0 = (grease_bytes[0] & 0xF0) + 0x0A;
    let grease1 = if ((grease_bytes[1] & 0xF0) + 0x0A) == grease0 {
        grease0 ^ 0x10
    } else {
        (grease_bytes[1] & 0xF0) + 0x0A
    };

    let ext = build_fake_tls_extensions(domain, grease0, grease1, &key_ticket, &x25519_pub)?;
    let mut body = Vec::with_capacity(128 + ext.len());
    body.extend_from_slice(&[0x03, 0x03]);
    let digest_pos_in_body = body.len();
    body.resize(digest_pos_in_body + 32, 0_u8);
    body.push(32);
    body.extend_from_slice(&session_id);
    body.extend_from_slice(&[0x00, 0x1E, grease0, grease0]);
    body.extend_from_slice(&[
        0x13, 0x01, 0x13, 0x02, 0x13, 0x03, 0xC0, 0x2B, 0xC0, 0x2F, 0xC0, 0x2C, 0xC0, 0x30, 0xCC,
        0xA9, 0xCC, 0xA8, 0xC0, 0x13, 0xC0, 0x14, 0x00, 0x9C, 0x00, 0x9D, 0x00, 0x2F, 0x00, 0x35,
    ]);
    body.extend_from_slice(&[0x01, 0x00]);
    let ext_len = u16::try_from(ext.len()).map_err(|_| MtprotoError::Crypto("ext len"))?;
    body.extend_from_slice(&ext_len.to_be_bytes());
    body.extend_from_slice(&ext);

    let handshake_len = u32::try_from(body.len()).map_err(|_| MtprotoError::Crypto("hs len"))?;
    let hs_be = handshake_len.to_be_bytes();
    let record_len =
        u16::try_from(body.len() + 4).map_err(|_| MtprotoError::Crypto("record len"))?;

    let mut packet = Vec::with_capacity(5 + 4 + body.len());
    packet.extend_from_slice(&[0x16, 0x03, 0x01]);
    packet.extend_from_slice(&record_len.to_be_bytes());
    packet.push(0x01); // ClientHello
    packet.extend_from_slice(&hs_be[1..4]);
    let digest_offset = packet.len() + digest_pos_in_body;
    packet.extend_from_slice(&body);

    let mut digest = hmac_sha256(key, &packet);
    let ts_le = unix_secs.to_le_bytes();
    for idx in 0..4 {
        digest[28 + idx] ^= ts_le[idx];
    }
    packet[digest_offset..digest_offset + FAKE_TLS_DIGEST_LEN].copy_from_slice(&digest);

    Ok(FakeTlsClientHello { packet, digest })
}

/// Verifies a fake-TLS `ServerHello` flight against `(key, client_digest)` and returns total bytes consumed.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] on malformed handshake records or digest mismatch, or
/// `Ok(0)` when more bytes are required.
pub fn verify_fake_tls_server_hello(
    key: &[u8; 16],
    client_digest: &[u8; FAKE_TLS_DIGEST_LEN],
    incoming: &[u8],
) -> Result<usize, MtprotoError> {
    let p1_len = FAKE_TLS_SERVER_HELLO_PART1.len() + 2;
    if incoming.len() < p1_len {
        return Ok(0);
    }
    if &incoming[..FAKE_TLS_SERVER_HELLO_PART1.len()] != FAKE_TLS_SERVER_HELLO_PART1 {
        return Err(MtprotoError::InvalidProxy {
            reason: "invalid fake-TLS ServerHello record prefix",
        });
    }
    let part2_len = usize::from(u16::from_be_bytes([
        incoming[FAKE_TLS_SERVER_HELLO_PART1.len()],
        incoming[FAKE_TLS_SERVER_HELLO_PART1.len() + 1],
    ]));
    let p123_len = p1_len + part2_len + FAKE_TLS_SERVER_HELLO_PART3.len() + 2;
    if p123_len > FAKE_TLS_MAX_SERVER_HELLO_BYTES {
        return Err(MtprotoError::InvalidProxy {
            reason: "fake-TLS ServerHello length exceeds 64 KiB",
        });
    }
    if incoming.len() < p123_len {
        return Ok(0);
    }
    let p3_start = p1_len + part2_len;
    if &incoming[p3_start..p3_start + FAKE_TLS_SERVER_HELLO_PART3.len()]
        != FAKE_TLS_SERVER_HELLO_PART3
    {
        return Err(MtprotoError::InvalidProxy {
            reason: "invalid fake-TLS ChangeCipherSpec / ServerHello tail",
        });
    }
    let part4_len = usize::from(u16::from_be_bytes([
        incoming[p123_len - 2],
        incoming[p123_len - 1],
    ]));
    let full_len = p123_len + part4_len;
    if !(FAKE_TLS_SERVER_DIGEST_OFFSET + FAKE_TLS_DIGEST_LEN..=FAKE_TLS_MAX_SERVER_HELLO_BYTES)
        .contains(&full_len)
    {
        return Err(MtprotoError::InvalidProxy {
            reason: "invalid fake-TLS full ServerHello length",
        });
    }
    if incoming.len() < full_len {
        return Ok(0);
    }

    let mut verify_buf = Vec::with_capacity(FAKE_TLS_DIGEST_LEN + full_len);
    verify_buf.extend_from_slice(client_digest);
    verify_buf.extend_from_slice(&incoming[..full_len]);
    let digest_start = FAKE_TLS_DIGEST_LEN + FAKE_TLS_SERVER_DIGEST_OFFSET;
    let received_digest: [u8; 32] = verify_buf[digest_start..digest_start + FAKE_TLS_DIGEST_LEN]
        .try_into()
        .map_err(|_| MtprotoError::InvalidProxy {
            reason: "server digest slice mismatch",
        })?;
    verify_buf[digest_start..digest_start + FAKE_TLS_DIGEST_LEN].fill(0);

    let expected_digest = hmac_sha256(key, &verify_buf);
    if constant_time_eq(&received_digest, &expected_digest) {
        Ok(full_len)
    } else {
        Err(MtprotoError::InvalidProxy {
            reason: "fake-TLS ServerHello HMAC-SHA256 verification failed",
        })
    }
}

/// Wraps outgoing obfuscated bytes into fake-TLS Application Data records (`\x17\x03\x03 <len>`).
pub fn encode_fake_tls_app_records(payload: &[u8], include_ccs_prefix: ToggleState) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 32);
    if include_ccs_prefix.is_enabled() {
        out.extend_from_slice(FAKE_TLS_CLIENT_PREFIX);
    }
    for chunk in payload.chunks(FAKE_TLS_MAX_PART_BYTES) {
        out.extend_from_slice(FAKE_TLS_APP_HEADER);
        let len_u16 = u16::try_from(chunk.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&len_u16.to_be_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

/// Decodes incoming fake-TLS Application Data (`\x17\x03\x03 <len>`) records back into payload chunks.
///
/// # Errors
///
/// Returns [`MtprotoError::InvalidProxy`] if a record does not begin with `\x17\x03\x03`.
pub fn decode_fake_tls_app_records(incoming: &mut Vec<u8>) -> Result<Vec<u8>, MtprotoError> {
    let mut decoded = Vec::new();
    let mut offset = 0_usize;
    let header_len = FAKE_TLS_APP_HEADER.len() + 2;

    while incoming.len().saturating_sub(offset) >= header_len {
        if &incoming[offset..offset + FAKE_TLS_APP_HEADER.len()] != FAKE_TLS_APP_HEADER {
            return Err(MtprotoError::InvalidProxy {
                reason: "invalid fake-TLS application data record prefix",
            });
        }
        let rec_len = usize::from(u16::from_be_bytes([
            incoming[offset + FAKE_TLS_APP_HEADER.len()],
            incoming[offset + FAKE_TLS_APP_HEADER.len() + 1],
        ]));
        if incoming.len().saturating_sub(offset + header_len) < rec_len {
            break;
        }
        let start = offset + header_len;
        decoded.extend_from_slice(&incoming[start..start + rec_len]);
        offset = start + rec_len;
    }

    if offset > 0 {
        incoming.drain(..offset);
    }
    Ok(decoded)
}

/// Outcome of a proxy latency probe honoring `AccountNetworkPower` (`feat/network-speed-poweroff`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProxyProbeResult {
    /// Proxy connected and completed handshake/tunnel probe in `rtt_ms` milliseconds.
    Online {
        /// Borrowed online account that ran the check, if account list was supplied.
        borrowed_account: Option<AccountId>,
        /// Measured round-trip time in milliseconds.
        rtt_ms: u32,
    },
    /// Every configured account is [`AccountNetworkPower::PoweredOff`]; UI should display `untested`.
    UntestedAllAccountsPoweredOff,
    /// Proxy check failed or timed out.
    Failed {
        /// Secret-safe error reason.
        reason: String,
    },
}

/// Selects the first [`AccountNetworkPower::Online`] account to execute proxy checks.
///
/// Implements `feat/network-speed-poweroff` parity: when the current account is powered off, proxy
/// verification borrows an active matching-mode account instead of reviving powered-off sockets.
pub fn select_account_for_proxy_probe(
    accounts: &[(AccountId, AccountNetworkPower)],
) -> Option<AccountId> {
    accounts
        .iter()
        .find(|(_, power)| *power == AccountNetworkPower::Online)
        .map(|(account, _)| *account)
}

/// Resolves `host:port` to a `SocketAddr`, using `hickory-resolver` when `host` is a domain.
///
/// # Errors
///
/// Returns [`MtprotoError::Dns`] or [`MtprotoError::InvalidProxy`] when resolution fails.
pub async fn resolve_host_addr(
    host: &str,
    port: u16,
    family: IpProtocolFamily,
) -> Result<SocketAddr, MtprotoError> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, port));
    }

    let resolver = Resolver::builder_tokio()
        .map_err(|err| MtprotoError::Dns(err.to_string()))?
        .build()
        .map_err(|err| MtprotoError::Dns(err.to_string()))?;
    let response = resolver
        .lookup_ip(host)
        .await
        .map_err(|err| MtprotoError::Dns(err.to_string()))?;

    let chosen = match family {
        IpProtocolFamily::PreferIpv6 => response
            .iter()
            .find(IpAddr::is_ipv6)
            .or_else(|| response.iter().next()),
        IpProtocolFamily::Ipv4Only => response
            .iter()
            .find(IpAddr::is_ipv4)
            .or_else(|| response.iter().next()),
    };

    chosen
        .map(|ip| SocketAddr::new(ip, port))
        .ok_or_else(|| MtprotoError::Dns(format!("no IP addresses resolved for `{host}`")))
}

/// Opens a TCP tunnel through an HTTP `CONNECT` proxy to `target`.
///
/// # Errors
///
/// Returns [`MtprotoError`] if DNS resolution, TCP connect, or HTTP 2xx `CONNECT` handshake fails.
pub async fn connect_http_tunnel(
    proxy_host: &str,
    proxy_port: u16,
    target: SocketAddr,
    auth: Option<&ProxyAuth>,
    family: IpProtocolFamily,
) -> Result<TcpStream, MtprotoError> {
    let proxy_addr = resolve_host_addr(proxy_host, proxy_port, family).await?;
    let mut stream = TcpStream::connect(proxy_addr).await?;
    let _ = stream.set_nodelay(true);

    let req = build_http_connect_request(&target.ip().to_string(), target.port(), auth);
    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    let mut head = Vec::with_capacity(512);
    let mut chunk = [0_u8; 512];
    loop {
        let read_n = stream.read(&mut chunk).await?;
        if read_n == 0 {
            return Err(MtprotoError::InvalidProxy {
                reason: "HTTP CONNECT proxy closed connection before 200 OK",
            });
        }
        head.extend_from_slice(&chunk[..read_n]);
        if parse_http_connect_response(&head)? > 0 {
            return Ok(stream);
        }
    }
}

/// Opens a TCP tunnel through a `SOCKS5` proxy to `target`.
///
/// # Errors
///
/// Returns [`MtprotoError`] if DNS resolution or SOCKS5 handshake fails.
pub async fn connect_socks5_tunnel(
    proxy_host: &str,
    proxy_port: u16,
    target: SocketAddr,
    auth: Option<&ProxyAuth>,
    family: IpProtocolFamily,
) -> Result<Socks5Stream<TcpStream>, MtprotoError> {
    let proxy_addr = resolve_host_addr(proxy_host, proxy_port, family).await?;
    match auth {
        Some(creds) if !creds.username.is_empty() || !creds.password.is_empty() => {
            Socks5Stream::connect_with_password(
                proxy_addr,
                target,
                creds.username.as_str(),
                creds.password.as_str(),
            )
            .await
            .map_err(|err| MtprotoError::Socks5(err.to_string()))
        }
        _ => Socks5Stream::connect(proxy_addr, target)
            .await
            .map_err(|err| MtprotoError::Socks5(err.to_string())),
    }
}

async fn probe_mtproto_proxy_handshake(
    host: &str,
    port: u16,
    secret_hex: &str,
    family: IpProtocolFamily,
) -> Result<(), MtprotoError> {
    let secret = parse_mtproto_secret(secret_hex)?;
    let addr = resolve_host_addr(host, port, family).await?;
    let mut stream = TcpStream::connect(addr).await?;
    let _ = stream.set_nodelay(true);
    if let MtprotoSecret::FakeTlsEe { key, sni_domain } = secret {
        let unix_secs = i32::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        )
        .unwrap_or(0);
        let hello = build_fake_tls_client_hello(&key, sni_domain.as_str(), unix_secs)?;
        stream.write_all(&hello.packet).await?;
        stream.flush().await?;
        let mut resp = Vec::with_capacity(1024);
        let mut buf = [0_u8; 1024];
        loop {
            let n = stream.read(&mut buf).await?;
            if n == 0 {
                return Err(MtprotoError::InvalidProxy {
                    reason: "MTProto ee proxy closed before ServerHello",
                });
            }
            resp.extend_from_slice(&buf[..n]);
            if verify_fake_tls_server_hello(&key, &hello.digest, &resp)? > 0 {
                break;
            }
        }
    } else {
        let (_, init) =
            ObfuscatedStreamCipher::generate(secret.protocol_tag(), Some(secret.key_bytes()))?;
        stream.write_all(&init).await?;
        stream.flush().await?;
    }
    Ok(())
}

/// Probes latency of `proxy` toward `(target_dc, env)` under [`PROXY_CHECK_TIMEOUT`].
///
/// When `accounts` is non-empty and all accounts are [`AccountNetworkPower::PoweredOff`], returns
/// [`ProxyProbeResult::UntestedAllAccountsPoweredOff`] without opening any sockets.
pub async fn probe_proxy_rtt_ms(
    proxy: &ProxyConfig,
    target_dc: DcId,
    env: Environment,
    family: IpProtocolFamily,
    accounts: &[(AccountId, AccountNetworkPower)],
) -> ProxyProbeResult {
    let borrowed_account = if accounts.is_empty() {
        None
    } else {
        match select_account_for_proxy_probe(accounts) {
            Some(acc) => Some(acc),
            None => return ProxyProbeResult::UntestedAllAccountsPoweredOff,
        }
    };

    if let Err(err) = validate_proxy_config(proxy) {
        return ProxyProbeResult::Failed {
            reason: err.to_string(),
        };
    }

    let Some(target_ip) = select_dc_ip(target_dc, env, family) else {
        return ProxyProbeResult::Failed {
            reason: format!("no built-in address for DC {}", target_dc.get()),
        };
    };
    let target = SocketAddr::new(target_ip, MTPROTO_PORT);
    let started = Instant::now();

    let probe_fut = async {
        match proxy {
            ProxyConfig::Disabled | ProxyConfig::System => {
                let _stream = TcpStream::connect(target).await?;
                Ok::<(), MtprotoError>(())
            }
            ProxyConfig::Socks5 { host, port, auth } => {
                let _stream =
                    connect_socks5_tunnel(host, *port, target, auth.as_ref(), family).await?;
                Ok(())
            }
            ProxyConfig::Http { host, port, auth } => {
                let _stream =
                    connect_http_tunnel(host, *port, target, auth.as_ref(), family).await?;
                Ok(())
            }
            ProxyConfig::Mtproto {
                host,
                port,
                secret_hex,
            } => probe_mtproto_proxy_handshake(host, *port, secret_hex, family).await,
            ProxyConfig::Web { .. } => Err(MtprotoError::Unsupported {
                reason: "Web proxy probe uses HTTPS WebView gateway rather than TCP ping",
            }),
            ProxyConfig::Vmess { .. } | ProxyConfig::Vless { .. } => {
                match crate::vmess_vless::resolve_bridge_upstream(proxy)? {
                    crate::vmess_vless::BridgeUpstream::Socks5(addr) => {
                        let _stream = TcpStream::connect(addr).await?;
                        Ok(())
                    }
                    crate::vmess_vless::BridgeUpstream::VlessTcp { host, port, .. }
                    | crate::vmess_vless::BridgeUpstream::DirectTcp { host, port } => {
                        let _stream = TcpStream::connect((host.as_str(), port)).await?;
                        Ok(())
                    }
                }
            }
            _ => Err(MtprotoError::InvalidProxy {
                reason: "unsupported proxy variant",
            }),
        }
    };

    match timeout(PROXY_CHECK_TIMEOUT, probe_fut).await {
        Ok(Ok(())) => ProxyProbeResult::Online {
            borrowed_account,
            rtt_ms: u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX),
        },
        Ok(Err(err)) => ProxyProbeResult::Failed {
            reason: err.to_string(),
        },
        Err(_) => ProxyProbeResult::Failed {
            reason: "proxy probe timed out after 20s".to_owned(),
        },
    }
}

fn constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0_u8;
    for idx in 0..32 {
        diff |= a[idx] ^ b[idx];
    }
    diff == 0
}

fn decode_hex(hex: &str) -> Result<Vec<u8>, MtprotoError> {
    if hex.len() % 2 != 0 {
        return Err(MtprotoError::InvalidProxy {
            reason: "hex string must have even length",
        });
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for pair in hex.as_bytes().chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(byte: u8) -> Result<u8, MtprotoError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(MtprotoError::InvalidProxy {
            reason: "invalid hex digit in secret",
        }),
    }
}

fn encode_hex(bytes: &[u8]) -> CompactString {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(char::from(DIGITS[usize::from(b >> 4)]));
        s.push(char::from(DIGITS[usize::from(b & 0x0F)]));
    }
    CompactString::from(s)
}

fn encode_base64_standard(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(char::from(
            ALPHABET[usize::try_from((triple >> 18) & 0x3F).unwrap_or(0)],
        ));
        out.push(char::from(
            ALPHABET[usize::try_from((triple >> 12) & 0x3F).unwrap_or(0)],
        ));
        if chunk.len() > 1 {
            out.push(char::from(
                ALPHABET[usize::try_from((triple >> 6) & 0x3F).unwrap_or(0)],
            ));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(
                ALPHABET[usize::try_from(triple & 0x3F).unwrap_or(0)],
            ));
        } else {
            out.push('=');
        }
    }
    out
}

fn decode_base64url(input: &str) -> Result<Vec<u8>, MtprotoError> {
    let trimmed = input.trim_end_matches('=');
    if trimmed.len() < 22 || trimmed.len() % 4 == 1 {
        return Err(MtprotoError::InvalidProxy {
            reason: "invalid base64url mtproto secret length",
        });
    }
    let mut out = Vec::with_capacity((trimmed.len() * 3) / 4);
    let mut buf = 0_u32;
    let mut bits = 0_u32;

    for &byte in trimmed.as_bytes() {
        let val = match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'a'..=b'z' => u32::from(byte - b'a' + 26),
            b'0'..=b'9' => u32::from(byte - b'0' + 52),
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => {
                return Err(MtprotoError::InvalidProxy {
                    reason: "invalid character in base64url secret",
                });
            }
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            let shift_byte = ((buf >> bits) & 0xFF).to_be_bytes()[3];
            out.push(shift_byte);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_crypto::ObfuscatedCipher;
    use tokio::net::TcpListener;

    #[test]
    fn parses_hex_and_base64url_dd_and_ee_secrets_and_redacts_debug() {
        let raw_16 = "000102030405060708090a0b0c0d0e0f";
        let sec16 = parse_mtproto_secret(raw_16).expect("valid 16B");
        assert_eq!(sec16.protocol_tag(), ObfuscatedProtocolTag::Intermediate);
        assert_eq!(sec16.to_hex(), raw_16);

        let dd_hex = "dd000102030405060708090a0b0c0d0e0f";
        let sec_dd = parse_mtproto_secret(dd_hex).expect("valid dd secret");
        assert_eq!(
            sec_dd.protocol_tag(),
            ObfuscatedProtocolTag::PaddedIntermediate
        );
        assert_eq!(sec_dd.to_hex(), dd_hex);
        assert!(!format!("{sec_dd:?}").contains("000102"));

        // `ee` + 16 zero bytes + "cloudflare.com" (636f7564... hex)
        let ee_hex = format!("ee{raw_16}{}", encode_hex(b"cloudflare.com"));
        let sec_ee = parse_mtproto_secret(&ee_hex).expect("valid ee secret");
        assert_eq!(sec_ee.sni_domain(), Some("cloudflare.com"));
        assert_eq!(sec_ee.to_hex(), ee_hex);

        // Base64url decoding of same `ee` secret (starts with `7` in base64url!).
        let mut ee_bytes = vec![0xEE_u8];
        ee_bytes.extend_from_slice(&[0x11; 16]);
        ee_bytes.extend_from_slice(b"example.com");
        let b64 = encode_base64_standard(&ee_bytes)
            .replace('+', "-")
            .replace('/', "_")
            .trim_end_matches('=')
            .to_owned();
        let parsed_b64 = parse_mtproto_secret(&b64).expect("base64url ee");
        assert_eq!(parsed_b64.sni_domain(), Some("example.com"));

        assert!(parse_mtproto_secret("bad").is_err());
        assert!(parse_mtproto_secret("aa000102030405060708090a0b0c0d0e0f").is_err());
    }

    #[test]
    fn obfuscated_aes256_ctr_matches_grammers_crypto_and_rejects_reserved_nonces() {
        let mut init = [0_u8; 64];
        for (i, b) in init.iter_mut().enumerate() {
            *b = u8::try_from((i * 7 + 3) & 0xFF).expect("byte");
        }
        init[0] = 0x42;
        init[4] = 0x99;
        assert!(is_valid_obfuscated_nonce(&init));

        let mut bad_http = init;
        bad_http[..4].copy_from_slice(b"POST");
        assert!(!is_valid_obfuscated_nonce(&bad_http));

        let mut bad_abridged = init;
        bad_abridged[0] = 0xEF;
        assert!(!is_valid_obfuscated_nonce(&bad_abridged));

        let mut ours = ObfuscatedStreamCipher::from_init_bytes(&init, None).expect("init ours");
        let mut reference = ObfuscatedCipher::new(&init);

        let mut a = b"Hello MTProto World 1234567890!".to_vec();
        let mut b = a.clone();
        ours.encrypt(&mut a);
        reference.encrypt(&mut b);
        assert_eq!(a, b, "AES-256-CTR tx keystream must match grammers_crypto");

        ours.decrypt(&mut a);
        reference.decrypt(&mut b);
        assert_eq!(a, b, "AES-256-CTR rx keystream must match grammers_crypto");
    }

    #[test]
    fn fake_tls_client_and_server_hello_hmac_and_app_records_roundtrip() {
        let key = [0x4A_u8; 16];
        let hello = build_fake_tls_client_hello(&key, "www.cloudflare.com", 1_760_000_000)
            .expect("build fake tls hello");
        assert!(hello.packet.len() >= 517);
        assert_eq!(&hello.packet[..3], &[0x16, 0x03, 0x01]);

        // Synthesize valid ServerHello matching fake-TLS protocol rules and verify HMAC.
        let part2 = b"\x02\x00\x00\x26\x03\x03\
            00000000000000000000000000000000\
            \x00\x13\x01\x00";
        let mut server_hello = Vec::new();
        server_hello.extend_from_slice(FAKE_TLS_SERVER_HELLO_PART1);
        server_hello
            .extend_from_slice(&u16::try_from(part2.len()).expect("part2 len").to_be_bytes());
        server_hello.extend_from_slice(part2);
        server_hello.extend_from_slice(FAKE_TLS_SERVER_HELLO_PART3);
        let part4 = b"ok";
        server_hello
            .extend_from_slice(&u16::try_from(part4.len()).expect("part4 len").to_be_bytes());
        server_hello.extend_from_slice(part4);

        let mut hmac_in = Vec::with_capacity(32 + server_hello.len());
        hmac_in.extend_from_slice(&hello.digest);
        hmac_in.extend_from_slice(&server_hello);
        hmac_in[32 + FAKE_TLS_SERVER_DIGEST_OFFSET..32 + FAKE_TLS_SERVER_DIGEST_OFFSET + 32]
            .fill(0);
        let mac = hmac_sha256(&key, &hmac_in);
        server_hello[FAKE_TLS_SERVER_DIGEST_OFFSET..FAKE_TLS_SERVER_DIGEST_OFFSET + 32]
            .copy_from_slice(&mac);

        let consumed = verify_fake_tls_server_hello(&key, &hello.digest, &server_hello)
            .expect("valid server hello");
        assert_eq!(consumed, server_hello.len());

        // Tampering 1 byte must fail verification.
        server_hello[FAKE_TLS_SERVER_DIGEST_OFFSET] ^= 0x01;
        assert!(verify_fake_tls_server_hello(&key, &hello.digest, &server_hello).is_err());

        // App record chunking & decoding.
        let payload = vec![0x5A_u8; FAKE_TLS_MAX_PART_BYTES + 123];
        let encoded = encode_fake_tls_app_records(&payload, ToggleState::Enabled);
        assert!(encoded.starts_with(FAKE_TLS_CLIENT_PREFIX));
        let mut without_ccs = encoded[FAKE_TLS_CLIENT_PREFIX.len()..].to_vec();
        let decoded = decode_fake_tls_app_records(&mut without_ccs).expect("decode app records");
        assert_eq!(decoded, payload);
        assert_eq!(without_ccs.len(), 0);
    }

    #[test]
    fn http_connect_header_formatting_and_proxy_redaction_never_leak_secrets() {
        let auth = ProxyAuth {
            username: CompactString::const_new("alice"),
            password: CompactString::const_new("s3cr3t"),
        };
        let req = build_http_connect_request("149.154.167.51", 443, Some(&auth));
        assert!(req.starts_with("CONNECT 149.154.167.51:443 HTTP/1.1\r\n"));
        assert!(req.contains("Proxy-Authorization: Basic YWxpY2U6czNjcjN0\r\n"));

        let ok = b"HTTP/1.1 200 Connection Established\r\nProxy-Agent: test\r\n\r\n";
        assert_eq!(parse_http_connect_response(ok).expect("200 OK"), ok.len());
        assert!(parse_http_connect_response(b"HTTP/1.1 407 Auth Required\r\n\r\n").is_err());

        let proxy = ProxyConfig::Mtproto {
            host: CompactString::const_new("proxy.example.com"),
            port: 8443,
            secret_hex: CompactString::const_new("dd000102030405060708090a0b0c0d0e0f"),
        };
        let redacted = format_redacted_proxy(&proxy);
        assert!(!redacted.contains("000102"));
        assert!(redacted.contains("proxy.example.com:8443"));

        let url = format_proxy_url(&proxy).expect("tg:// url");
        assert!(url.starts_with("tg://proxy?server=proxy.example.com&port=8443&secret="));
    }

    #[tokio::test]
    async fn loopback_http_connect_tunnel_and_powered_off_account_borrow_work() {
        let acc1 = AccountId::try_new(1001).expect("acc1");
        let acc2 = AccountId::try_new(1002).expect("acc2");
        assert_eq!(
            select_account_for_proxy_probe(&[
                (acc1, AccountNetworkPower::PoweredOff),
                (acc2, AccountNetworkPower::Online),
            ]),
            Some(acc2)
        );
        assert_eq!(
            select_account_for_proxy_probe(&[(acc1, AccountNetworkPower::PoweredOff)]),
            None
        );

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback http proxy");
        let proxy_addr = listener.local_addr().expect("proxy addr");

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept CONNECT");
            let mut buf = [0_u8; 512];
            let n = sock.read(&mut buf).await.expect("read request");
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("CONNECT 149.154.175.50:443 HTTP/1.1"));
            sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .expect("write 200");
        });

        let proxy = ProxyConfig::Http {
            host: CompactString::from(proxy_addr.ip().to_string()),
            port: proxy_addr.port(),
            auth: None,
        };
        let target_res = probe_proxy_rtt_ms(
            &proxy,
            DcId::DC1,
            Environment::Prod,
            IpProtocolFamily::Ipv4Only,
            &[(acc1, AccountNetworkPower::PoweredOff)],
        )
        .await;
        assert_eq!(target_res, ProxyProbeResult::UntestedAllAccountsPoweredOff);

        let online_res = probe_proxy_rtt_ms(
            &proxy,
            DcId::DC1,
            Environment::Prod,
            IpProtocolFamily::Ipv4Only,
            &[
                (acc1, AccountNetworkPower::PoweredOff),
                (acc2, AccountNetworkPower::Online),
            ],
        )
        .await;
        match online_res {
            ProxyProbeResult::Online {
                borrowed_account, ..
            } => assert_eq!(borrowed_account, Some(acc2)),
            other => panic!("expected Online probe via borrowed account, got {other:?}"),
        }
        server.await.expect("server join");
    }
}
