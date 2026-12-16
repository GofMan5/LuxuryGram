//! `MTProto` configuration, DC topology, credential injection, and transfer tuning.

use core::fmt;
use std::net::{SocketAddrV4, SocketAddrV6};
use std::num::NonZeroUsize;

use compact_str::CompactString;
use grammers_mtproto::transport;
use grammers_mtsender::ConnectionParams;
use luxurygram_domain::{DcCluster, DcId, ProxyConfig, WsTransportMode};
use serde::{Deserialize, Serialize};

use crate::MtprotoError;
use crate::device_identity::{
    detect_system_lang_code, detect_user_lang_code, format_init_app_version,
};

pub use crate::dc_topology::{
    builtin_dc_endpoints, builtin_dc_ipv4, builtin_dc_ipv6, is_supported_dc, select_dc_ip,
};
pub use crate::device_identity::{detect_device_model, detect_system_version};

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
            device_model: detect_device_model(),
            system_version: detect_system_version(),
            system_lang_code: detect_system_lang_code(),
            lang_code: detect_user_lang_code(),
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
            app_version: format_init_app_version(&self.app_version),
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

#[cfg(test)]
mod tests {
    use super::{
        LUXURY_PRODUCT_NAME, LUXURY_PRODUCT_VERSION, MtprotoConfig, UPSTREAM_APP_VERSION,
        detect_device_model, detect_system_version,
    };
    use crate::device_identity::{
        format_windows_system_version, primary_locale_subtag, sanitize_device_model,
        target_arch_label,
    };

    #[test]
    fn init_connection_app_version_matches_tdesktop_format() {
        let params = MtprotoConfig::default().to_connection_params();
        let expected = format!("{UPSTREAM_APP_VERSION} {}", target_arch_label());
        assert_eq!(
            params.app_version, expected,
            "initConnection app_version must follow `<UPSTREAM_APP_VERSION> <arch>`"
        );
        #[cfg(target_arch = "x86_64")]
        assert_eq!(
            params.app_version, "7.5.1 x64",
            "x86_64 builds must advertise `7.5.1 x64`"
        );
        assert!(
            !params.app_version.contains(LUXURY_PRODUCT_VERSION),
            "initConnection app_version must not append product version"
        );
    }

    #[test]
    fn detect_system_version_formats_windows_releases_and_avoids_raw_os_literal() {
        let detected = detect_system_version();
        assert!(!detected.is_empty(), "system_version must be non-empty");
        assert_ne!(
            detected.as_str(),
            "windows",
            "system_version must never be raw `windows`"
        );
        assert_eq!(
            format_windows_system_version(
                &os_info::Version::Semantic(10, 0, 22_631),
                Some(22_631),
                "x64"
            ),
            "Windows 11 x64",
            "build >= 22000 must format as Windows 11"
        );
        assert_eq!(
            format_windows_system_version(
                &os_info::Version::Semantic(10, 0, 19_045),
                Some(26_100),
                "x64"
            ),
            "Windows 11 x64",
            "registry CurrentBuildNumber >= 22000 must upgrade Win 11 detection"
        );
        assert_eq!(
            format_windows_system_version(
                &os_info::Version::Semantic(10, 0, 19_045),
                Some(19_045),
                "x64"
            ),
            "Windows 10 x64",
            "build < 22000 must format as Windows 10"
        );
    }

    #[test]
    fn device_model_rejects_oem_placeholders_and_uses_board_or_pc_fallback() {
        assert_eq!(
            sanitize_device_model(Some("To be filled by O.E.M."), Some("H510M H")),
            "H510M H",
            "generic OEM system product must fall back to real BaseBoardProduct"
        );
        assert_eq!(
            sanitize_device_model(Some("System Product Name"), Some("ROG STRIX B650E")),
            "ROG STRIX B650E",
            "generic System Product Name must fall back to motherboard product"
        );
        #[cfg(target_pointer_width = "64")]
        assert_eq!(
            sanitize_device_model(Some("Default string"), Some("All Series")),
            "PC 64bit",
            "when both DMI fields are generic placeholders, 64-bit host falls back to PC 64bit"
        );
        let detected = detect_device_model();
        assert!(
            !detected.contains(LUXURY_PRODUCT_NAME),
            "device_model must never leak app product branding"
        );
        assert_ne!(
            detected.to_ascii_lowercase(),
            "to be filled by o.e.m.",
            "detected device_model must reject O.E.M. placeholders"
        );
    }

    #[test]
    fn locale_detection_populates_primary_iso_subtags() {
        assert_eq!(primary_locale_subtag("ru-RU"), "ru", "BCP-47 ru-RU -> ru");
        assert_eq!(
            primary_locale_subtag("ru_RU.UTF-8"),
            "ru",
            "POSIX ru_RU.UTF-8 -> ru"
        );
        assert_eq!(primary_locale_subtag("en-US"), "en", "en-US -> en");
        assert_eq!(primary_locale_subtag("C.UTF-8"), "en", "C.UTF-8 -> en");
        assert_eq!(primary_locale_subtag(""), "en", "empty locale -> en");

        let cfg = MtprotoConfig::default();
        assert!(
            matches!(cfg.system_lang_code.len(), 2 | 3),
            "system_lang_code must be compact ISO language code: {}",
            cfg.system_lang_code
        );
        assert!(
            matches!(cfg.lang_code.len(), 2 | 3),
            "lang_code must be compact ISO language code: {}",
            cfg.lang_code
        );
    }
}
