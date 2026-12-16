//! `MTProto` configuration, DC topology, credential injection, and transfer tuning.

use core::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::num::NonZeroUsize;

use compact_str::CompactString;
use grammers_mtproto::transport;
use grammers_mtsender::ConnectionParams;
use luxurygram_domain::{DcCluster, DcId, ProxyConfig, WsTransportMode};
use serde::{Deserialize, Serialize};

use crate::MtprotoError;

/// Upstream Telegram protocol compatibility version (`AppVersion = 7_005_001`).
pub const UPSTREAM_APP_VERSION: &str = "7.5.1";
/// Open-source Telegram Desktop fallback `api_id` (`.github/workflows/win.yml` / `release.yml`).
pub const OPEN_DESKTOP_API_ID: i32 = 611_335;
/// Open-source Telegram Desktop fallback `api_hash` (`.github/workflows/win.yml` / `release.yml`).
pub const OPEN_DESKTOP_API_HASH: &str = "d524b414d21f4d37f08684c1df41ac9c";
/// `LuxuryGram` product display name sent in device/client metadata.
pub const LUXURY_PRODUCT_NAME: &str = "LuxuryGram Desktop";
/// `LuxuryGram` product version baseline (`LuxuryVersionStr`).
pub const LUXURY_PRODUCT_VERSION: &str = "1.0.26";
/// Default Telegram `MTProto` port.
pub const MTPROTO_PORT: u16 = 443;

/// Standard download part size (`128 KiB`).
pub const DOWNLOAD_CHUNK_BYTES: usize = 128 * 1024;
/// Minimum adaptive upload chunk size (`32 KiB`).
pub const UPLOAD_MIN_CHUNK_BYTES: usize = 32 * 1024;
/// Maximum adaptive upload chunk size (`512 KiB`).
pub const UPLOAD_MAX_CHUNK_BYTES: usize = 512 * 1024;
/// Big-file threshold (`1 MiB`) where boosted uploads jump directly to `512 KiB` parts.
pub const BOOSTED_UPLOAD_THRESHOLD_BYTES: u64 = 1024 * 1024;

/// Telegram server environment selection.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[non_exhaustive]
pub enum Environment {
    /// Production datacenters (`DC 1..=5` and `DC 203`).
    #[default]
    Prod,
    /// Telegram test datacenters (`DC 1..=3`).
    Test,
}

/// IP family selection for `MTProto` direct TCP and DC resolution.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant IP preference replacing a boolean flag"
)]
pub enum IpProtocolFamily {
    /// Connect over IPv4 addresses.
    #[default]
    Ipv4Only,
    /// Prefer IPv6 addresses when present.
    PreferIpv6,
}

/// Multi-session speed boost toggle (`feat/network-speed-poweroff`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant tuning switch replacing a boolean parameter"
)]
pub enum SpeedBoostMode {
    /// Standard upstream concurrency (`8` sessions/DC, `2 MiB` dl / `1 MiB` ul inflight).
    #[default]
    Standard,
    /// `networkSpeedBoost` (`16` sessions/DC, `4 MiB` dl / `2 MiB` ul inflight, halved interval).
    Boosted,
}

/// Built-in Telegram datacenter endpoint addresses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DcEndpoint {
    /// Datacenter number.
    pub dc: DcId,
    /// Cluster role (`Main` or `Media`).
    pub cluster: DcCluster,
    /// Server environment (`Prod` or `Test`).
    pub environment: Environment,
    /// Built-in IPv4 socket endpoint.
    pub ipv4: Option<SocketAddrV4>,
    /// Built-in IPv6 socket endpoint.
    pub ipv6: Option<SocketAddrV6>,
}

/// Media upload/download concurrency and chunking parameters derived from [`SpeedBoostMode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferTuning {
    /// Maximum concurrent DC connections per transfer direction (`8` or `16`).
    pub sessions_per_dc: usize,
    /// Download request chunk size (`128 KiB`).
    pub download_chunk_bytes: usize,
    /// Per-session download inflight buffer (`2 MiB` standard, `4 MiB` boosted).
    pub download_inflight_bytes: usize,
    /// Minimum adaptive upload part size (`32 KiB`).
    pub upload_min_chunk_bytes: usize,
    /// Maximum adaptive upload part size (`512 KiB`).
    pub upload_max_chunk_bytes: usize,
    /// Per-session upload inflight budget (`1 MiB` standard, `2 MiB` boosted).
    pub upload_inflight_bytes: usize,
    /// Spacing between concurrent upload chunks (`1000 ms` standard, `500 ms` boosted).
    pub upload_interval_ms: u64,
}

impl TransferTuning {
    /// Computes transfer parameters for the given [`SpeedBoostMode`].
    pub const fn for_mode(mode: SpeedBoostMode) -> Self {
        match mode {
            SpeedBoostMode::Standard => Self {
                sessions_per_dc: 8,
                download_chunk_bytes: DOWNLOAD_CHUNK_BYTES,
                download_inflight_bytes: 16 * DOWNLOAD_CHUNK_BYTES,
                upload_min_chunk_bytes: UPLOAD_MIN_CHUNK_BYTES,
                upload_max_chunk_bytes: UPLOAD_MAX_CHUNK_BYTES,
                upload_inflight_bytes: 1024 * 1024,
                upload_interval_ms: 1_000,
            },
            SpeedBoostMode::Boosted => Self {
                sessions_per_dc: 16,
                download_chunk_bytes: DOWNLOAD_CHUNK_BYTES,
                download_inflight_bytes: 32 * DOWNLOAD_CHUNK_BYTES,
                upload_min_chunk_bytes: UPLOAD_MIN_CHUNK_BYTES,
                upload_max_chunk_bytes: UPLOAD_MAX_CHUNK_BYTES,
                upload_inflight_bytes: 2 * 1024 * 1024,
                upload_interval_ms: 500,
            },
        }
    }

    /// Selects the optimal upload part size (`32..=512 KiB`) for `file_size_bytes`.
    pub const fn recommended_upload_chunk_bytes(&self, file_size_bytes: u64) -> usize {
        if self.sessions_per_dc >= 16 && file_size_bytes >= BOOSTED_UPLOAD_THRESHOLD_BYTES {
            return self.upload_max_chunk_bytes;
        }
        if file_size_bytes >= 10 * 1024 * 1024 {
            self.upload_max_chunk_bytes
        } else if file_size_bytes >= BOOSTED_UPLOAD_THRESHOLD_BYTES {
            128 * 1024
        } else {
            self.upload_min_chunk_bytes
        }
    }
}

/// Telegram developer API credentials injected via config or environment (never hardcoded).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiCredentials {
    /// Positive Telegram developer `api_id`.
    pub api_id: i32,
    /// Telegram developer `api_hash` (redacted in `Debug`).
    pub api_hash: CompactString,
}

impl ApiCredentials {
    /// Validates and constructs [`ApiCredentials`].
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::InvalidCredentials`] if `api_id <= 0` or `api_hash` is not
    /// 32 hexadecimal characters.
    pub fn try_new(api_id: i32, api_hash: impl AsRef<str>) -> Result<Self, MtprotoError> {
        let hash = api_hash.as_ref().trim();
        if api_id <= 0 || hash.len() != 32 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(MtprotoError::InvalidCredentials);
        }
        Ok(Self {
            api_id,
            api_hash: CompactString::from(hash),
        })
    }

    /// Returns open-source Telegram Desktop fallback credentials when env vars are unset.
    pub const fn open_desktop_fallback() -> Self {
        Self {
            api_id: OPEN_DESKTOP_API_ID,
            api_hash: CompactString::const_new(OPEN_DESKTOP_API_HASH),
        }
    }

    /// Reads credentials from `TDESKTOP_API_ID` and `TDESKTOP_API_HASH` environment variables.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::MissingCredentials`] when either variable is unset, or
    /// [`MtprotoError::InvalidCredentials`] if malformed.
    pub fn from_env() -> Result<Self, MtprotoError> {
        let id_raw =
            std::env::var("TDESKTOP_API_ID").map_err(|_| MtprotoError::MissingCredentials)?;
        let hash_raw =
            std::env::var("TDESKTOP_API_HASH").map_err(|_| MtprotoError::MissingCredentials)?;
        let api_id: i32 = id_raw
            .trim()
            .parse()
            .map_err(|_| MtprotoError::InvalidCredentials)?;
        Self::try_new(api_id, hash_raw)
    }
}

impl fmt::Debug for ApiCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiCredentials")
            .field("api_id", &self.api_id)
            .field("api_hash", &"<redacted>")
            .finish()
    }
}

/// Runtime `MTProto` connection, device-identity, and transport configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MtprotoConfig {
    /// Developer credentials (`None` until injected by caller or environment).
    pub credentials: Option<ApiCredentials>,
    /// Target Telegram environment (`Prod` or `Test`).
    pub environment: Environment,
    /// Upstream `initConnection` application version string (`"7.5.1"`).
    pub app_version: CompactString,
    /// Device model string reported in `initConnection`.
    pub device_model: CompactString,
    /// OS version string reported in `initConnection`.
    pub system_version: CompactString,
    /// System ISO 639-1 language code.
    pub system_lang_code: CompactString,
    /// UI language code.
    pub lang_code: CompactString,
    /// IPv4 vs IPv6 preference.
    pub ip_family: IpProtocolFamily,
    /// Built-in WebSocket transport mode.
    pub ws_mode: WsTransportMode,
    /// Active proxy configuration.
    pub proxy: ProxyConfig,
    /// Multi-session speed boost state.
    pub speed_boost: SpeedBoostMode,
}

impl Default for MtprotoConfig {
    fn default() -> Self {
        Self {
            credentials: None,
            environment: Environment::Prod,
            app_version: CompactString::const_new(UPSTREAM_APP_VERSION),
            device_model: CompactString::from(format!(
                "{LUXURY_PRODUCT_NAME} ({} {})",
                std::env::consts::OS,
                std::env::consts::ARCH
            )),
            system_version: CompactString::from(std::env::consts::OS),
            system_lang_code: CompactString::const_new("en"),
            lang_code: CompactString::const_new("en"),
            ip_family: IpProtocolFamily::Ipv4Only,
            ws_mode: WsTransportMode::Auto,
            proxy: ProxyConfig::Disabled,
            speed_boost: SpeedBoostMode::Standard,
        }
    }
}

impl MtprotoConfig {
    /// Builds default configuration, loading `TDESKTOP_API_ID`/`TDESKTOP_API_HASH` from environment
    /// or falling back to open-source Telegram Desktop credentials so login works out of the box.
    pub fn from_env_optional() -> Self {
        Self {
            credentials: Some(
                ApiCredentials::from_env()
                    .unwrap_or_else(|_| ApiCredentials::open_desktop_fallback()),
            ),
            ..Self::default()
        }
    }

    /// Ensures open-source fallback credentials are populated if none were provided.
    #[must_use]
    pub fn with_open_fallback(mut self) -> Self {
        if self.credentials.is_none() {
            self.credentials = Some(ApiCredentials::open_desktop_fallback());
        }
        self
    }

    /// Attaches validated API credentials.
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::InvalidCredentials`] if credentials fail validation.
    pub fn with_credentials(
        mut self,
        api_id: i32,
        api_hash: impl AsRef<str>,
    ) -> Result<Self, MtprotoError> {
        self.credentials = Some(ApiCredentials::try_new(api_id, api_hash)?);
        Ok(self)
    }

    /// Returns injected credentials or [`MtprotoError::MissingCredentials`].
    ///
    /// # Errors
    ///
    /// Returns [`MtprotoError::MissingCredentials`] when credentials have not been injected.
    pub fn require_credentials(&self) -> Result<&ApiCredentials, MtprotoError> {
        self.credentials
            .as_ref()
            .ok_or(MtprotoError::MissingCredentials)
    }

    /// Returns the active media transfer tuning profile.
    pub const fn transfer_tuning(&self) -> TransferTuning {
        TransferTuning::for_mode(self.speed_boost)
    }

    /// Converts settings into `grammers-mtsender` [`ConnectionParams`].
    ///
    /// Note: `SOCKS5` proxies map natively onto `ConnectionParams::proxy_url`, while `HTTP`,
    /// `MTProto`, `Web`, and WebSocket `MTProto` transports are driven by `crates/mtproto`'s custom
    /// tunnels and frame adapters.
    pub fn to_connection_params(&self) -> ConnectionParams {
        let proxy_url = match &self.proxy {
            ProxyConfig::Socks5 { host, port, auth } => Some(match auth {
                Some(creds) if !creds.username.is_empty() => format!(
                    "socks5://{}:{}@{host}:{port}",
                    creds.username, creds.password
                ),
                _ => format!("socks5://{host}:{port}"),
            }),
            _ => None,
        };

        ConnectionParams {
            device_model: self.device_model.to_string(),
            system_version: self.system_version.to_string(),
            app_version: format!("{} ({LUXURY_PRODUCT_VERSION})", self.app_version),
            system_lang_code: self.system_lang_code.to_string(),
            lang_code: self.lang_code.to_string(),
            use_ipv6: matches!(self.ip_family, IpProtocolFamily::PreferIpv6),
            proxy_url,
            updates_channel_capacity: NonZeroUsize::new(512).unwrap_or(NonZeroUsize::MIN),
            transport: Box::new(|| Box::new(transport::Full::new())),
            ..ConnectionParams::default()
        }
    }
}

/// Built-in default IPv4 addresses matching `Telegram/SourceFiles/mtproto/mtproto_dc_options.cpp`.
pub const fn builtin_dc_ipv4(dc: u16, env: Environment) -> Option<Ipv4Addr> {
    match env {
        Environment::Test => match dc {
            1 => Some(Ipv4Addr::new(149, 154, 175, 10)),
            2 => Some(Ipv4Addr::new(149, 154, 167, 40)),
            3 => Some(Ipv4Addr::new(149, 154, 175, 117)),
            _ => None,
        },
        Environment::Prod => match dc {
            1 => Some(Ipv4Addr::new(149, 154, 175, 50)),
            2 => Some(Ipv4Addr::new(149, 154, 167, 51)),
            3 => Some(Ipv4Addr::new(149, 154, 175, 100)),
            4 => Some(Ipv4Addr::new(149, 154, 167, 91)),
            5 => Some(Ipv4Addr::new(149, 154, 171, 5)),
            203 => Some(Ipv4Addr::new(91, 105, 192, 100)),
            _ => None,
        },
    }
}

/// Built-in default IPv6 addresses matching `Telegram/SourceFiles/mtproto/mtproto_dc_options.cpp`.
pub const fn builtin_dc_ipv6(dc: u16, env: Environment) -> Option<Ipv6Addr> {
    match env {
        Environment::Test => match dc {
            1 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23d, 0xf001, 0, 0, 0, 0x000e,
            )),
            2 => Some(Ipv6Addr::new(
                0x2001, 0x067c, 0x04e8, 0xf002, 0, 0, 0, 0x000e,
            )),
            3 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23d, 0xf003, 0, 0, 0, 0x000e,
            )),
            _ => None,
        },
        Environment::Prod => match dc {
            1 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23d, 0xf001, 0, 0, 0, 0x000a,
            )),
            2 => Some(Ipv6Addr::new(
                0x2001, 0x067c, 0x04e8, 0xf002, 0, 0, 0, 0x000a,
            )),
            3 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23d, 0xf003, 0, 0, 0, 0x000a,
            )),
            4 => Some(Ipv6Addr::new(
                0x2001, 0x067c, 0x04e8, 0xf004, 0, 0, 0, 0x000a,
            )),
            5 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23f, 0xf005, 0, 0, 0, 0x000a,
            )),
            _ => None,
        },
    }
}

/// Returns whether `(dc, env)` is part of Telegram's built-in topology.
pub const fn is_supported_dc(dc: u16, env: Environment) -> bool {
    match env {
        Environment::Test => matches!(dc, 1..=3),
        Environment::Prod => matches!(dc, 1..=5 | 203),
    }
}

/// Enumerates all built-in DC endpoints for `env` and `cluster`.
pub fn builtin_dc_endpoints(env: Environment, cluster: DcCluster) -> Vec<DcEndpoint> {
    let ids: &[u16] = match env {
        Environment::Prod => &[1, 2, 3, 4, 5, 203],
        Environment::Test => &[1, 2, 3],
    };

    ids.iter()
        .filter_map(|&raw_dc| {
            let dc = DcId::try_new(raw_dc).ok()?;
            Some(DcEndpoint {
                dc,
                cluster,
                environment: env,
                ipv4: builtin_dc_ipv4(raw_dc, env).map(|ip| SocketAddrV4::new(ip, MTPROTO_PORT)),
                ipv6: builtin_dc_ipv6(raw_dc, env)
                    .map(|ip| SocketAddrV6::new(ip, MTPROTO_PORT, 0, 0)),
            })
        })
        .collect()
}

/// Selects preferred socket IP according to [`IpProtocolFamily`].
pub fn select_dc_ip(dc: DcId, env: Environment, family: IpProtocolFamily) -> Option<IpAddr> {
    match family {
        IpProtocolFamily::PreferIpv6 => builtin_dc_ipv6(dc.get(), env)
            .map(IpAddr::V6)
            .or_else(|| builtin_dc_ipv4(dc.get(), env).map(IpAddr::V4)),
        IpProtocolFamily::Ipv4Only => builtin_dc_ipv4(dc.get(), env).map(IpAddr::V4),
    }
}
