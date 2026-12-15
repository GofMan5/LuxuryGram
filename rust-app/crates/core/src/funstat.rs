//! `FunStat` OSINT HTTP client (`funStatEnabled` + JWT gated, 8 MiB/entry cache, 7d/1h TTL).

use std::collections::BTreeMap;
use std::time::Duration;

use foldhash::{HashMap, HashMapExt};
use luxurygram_domain::{ClockPort, DomainError, ToggleState};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::CoreError;

/// Cache TTL for free `FunStat` summary/reputation/group-count endpoints (`1 hour`).
pub const FUNSTAT_FREE_CACHE_TTL_MS: i64 = 60 * 60 * 1000;

/// Cache TTL for paid `FunStat` OSINT endpoints (`7 days`).
pub const FUNSTAT_PAID_CACHE_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Maximum cached entries in `luxury_funstat_cache.json` (`512`).
pub const MAX_FUNSTAT_CACHE_ENTRIES: usize = 512;

/// Maximum persisted body size per `FunStat` entry (`8 MiB`).
pub const MAX_FUNSTAT_ENTRY_BYTES: usize = 8 * 1024 * 1024;

const DEFAULT_FUNSTAT_BASE_URL: &str = "http://fun-stat-bot.net";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
const CACHE_SCHEMA_VERSION: u32 = 1;

/// Supported `FunStat` API endpoints with free vs paid classification.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FunStatEndpoint {
    /// Free minimal user stats (`/api/v1/users/{id}/stats_min`, 1h TTL).
    UserStatsMin {
        /// Telegram user ID.
        user_id: i64,
    },
    /// Free user reputation (`/api/v1/users/reputation?id={id}`, 1h TTL).
    UserReputation {
        /// Telegram user ID.
        user_id: i64,
    },
    /// Free group membership count (`/api/v1/users/{id}/groups_count`, 1h TTL).
    UserGroupsCount {
        /// Telegram user ID.
        user_id: i64,
    },
    /// Paid full user stats (`/api/v1/users/{id}/stats`, 7d TTL).
    UserStatsFull {
        /// Telegram user ID.
        user_id: i64,
    },
    /// Paid display name history (`/api/v1/users/{id}/names`, 7d TTL).
    UserNames {
        /// Telegram user ID.
        user_id: i64,
    },
    /// Paid `@username` history (`/api/v1/users/{id}/usernames`, 7d TTL).
    UserUsernames {
        /// Telegram user ID.
        user_id: i64,
    },
    /// Paid groups list (`/api/v1/users/{id}/groups`, 7d TTL).
    UserGroups {
        /// Telegram user ID.
        user_id: i64,
    },
    /// Paid paged messages (`/api/v1/users/{id}/messages`, 7d TTL).
    UserMessages {
        /// Telegram user ID.
        user_id: i64,
        /// Optional group filter.
        group_id: Option<i64>,
        /// Optional text substring query.
        text_contains: Option<String>,
        /// 1-based page number.
        page: u32,
        /// Page size (`1..=100`).
        page_size: u16,
    },
    /// Paid global text search (`/api/v1/text/search`, 7d TTL).
    GlobalTextSearch {
        /// Query string.
        input: String,
        /// 1-based page number.
        page: u32,
        /// Page size (`1..=100`).
        page_size: u16,
    },
}

impl FunStatEndpoint {
    /// Returns whether this endpoint incurs paid credit usage (7-day TTL).
    pub const fn is_paid(&self) -> bool {
        !matches!(
            self,
            Self::UserStatsMin { .. } | Self::UserReputation { .. } | Self::UserGroupsCount { .. }
        )
    }

    /// Returns the cache TTL in milliseconds (`1h` free, `7d` paid).
    pub const fn cache_ttl_ms(&self) -> i64 {
        if self.is_paid() {
            FUNSTAT_PAID_CACHE_TTL_MS
        } else {
            FUNSTAT_FREE_CACHE_TTL_MS
        }
    }

    /// Formats the relative API path and query string.
    pub fn path_and_query(&self) -> String {
        match self {
            Self::UserStatsMin { user_id } => format!("/api/v1/users/{user_id}/stats_min"),
            Self::UserReputation { user_id } => {
                format!("/api/v1/users/reputation?id={user_id}")
            }
            Self::UserGroupsCount { user_id } => {
                format!("/api/v1/users/{user_id}/groups_count")
            }
            Self::UserStatsFull { user_id } => format!("/api/v1/users/{user_id}/stats"),
            Self::UserNames { user_id } => format!("/api/v1/users/{user_id}/names"),
            Self::UserUsernames { user_id } => format!("/api/v1/users/{user_id}/usernames"),
            Self::UserGroups { user_id } => format!("/api/v1/users/{user_id}/groups"),
            Self::UserMessages {
                user_id,
                group_id,
                text_contains,
                page,
                page_size,
            } => {
                let mut ser = url::form_urlencoded::Serializer::new(String::new());
                if let Some(gid) = group_id
                    && *gid != 0
                {
                    ser.append_pair("group_id", &gid.to_string());
                }
                if let Some(q) = text_contains
                    && !q.trim().is_empty()
                {
                    ser.append_pair("text_contains", q.trim());
                }
                ser.append_pair("page", &(*page).max(1).to_string());
                ser.append_pair("pageSize", &(*page_size).clamp(1, 100).to_string());
                let q = ser.finish();
                format!("/api/v1/users/{user_id}/messages?{q}")
            }
            Self::GlobalTextSearch {
                input,
                page,
                page_size,
            } => {
                let mut ser = url::form_urlencoded::Serializer::new(String::new());
                ser.append_pair("input", input.trim());
                ser.append_pair("page", &(*page).max(1).to_string());
                ser.append_pair("pageSize", &(*page_size).clamp(1, 100).to_string());
                let q = ser.finish();
                format!("/api/v1/text/search?{q}")
            }
        }
    }
}

/// Cache refresh policy replacing raw boolean flags (`max-fn-params-bools = 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant FunStat cache policy"
)]
pub enum CacheMode {
    /// Serve valid unexpired cache entries before issuing network requests.
    PreferCache,
    /// Bypass cache and fetch fresh data from the server.
    ForceRefresh,
}

/// Persisted `FunStat` cache entry (`8 MiB` body cap).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunStatCacheEntry {
    /// Raw JSON body string.
    pub body: String,
    /// HTTP status code (`200`).
    pub http_status: u16,
    /// Fetch timestamp (Unix ms).
    pub fetched_at_ms: i64,
    /// Expiration timestamp (Unix ms).
    pub expires_at_ms: i64,
}

/// Snapshot of a fetched/cached `FunStat` JSON response.
#[derive(Debug, Clone, PartialEq)]
pub struct FunStatResponse {
    /// HTTP status code.
    pub http_status: u16,
    /// Parsed JSON payload.
    pub json: Value,
    /// Reported credit cost for the request if provided by the API envelope.
    pub request_cost: Option<f64>,
    /// Remaining credit balance if provided by the API envelope.
    pub current_balance: Option<f64>,
    /// Whether this response was served from local cache.
    pub from_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedFunStatCache {
    version: u32,
    key_fingerprint: Option<String>,
    balance: Option<f64>,
    entries: BTreeMap<String, FunStatCacheEntry>,
}

/// Normalizes a `FunStat` server base URL (trimming spaces/trailing slashes, defaulting to canonical host).
pub fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        DEFAULT_FUNSTAT_BASE_URL.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Computes the 16-hex-char SHA-256 fingerprint of the configured JWT key.
pub fn jwt_fingerprint(jwt: &str) -> Option<String> {
    let clean = jwt.trim();
    if clean.is_empty() {
        return None;
    }
    let digest = Sha256::digest(clean.as_bytes());
    let mut out = String::with_capacity(16);
    for byte in &digest[..8] {
        use core::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    Some(out)
}

#[derive(Debug, Default)]
struct FunStatState {
    enabled: bool,
    jwt: String,
    key_fingerprint: Option<String>,
    base_url: String,
    balance: Option<f64>,
    cache: HashMap<String, FunStatCacheEntry>,
}

/// Gated `FunStat` OSINT client with JWT auth, 8 MiB/entry cap, and 1h/7d TTL cache.
pub struct FunStatClient {
    http: reqwest::Client,
    state: Mutex<FunStatState>,
}

impl core::fmt::Debug for FunStatClient {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let state = self.state.lock();
        f.debug_struct("FunStatClient")
            .field("enabled", &state.enabled)
            .field("has_jwt", &!state.jwt.is_empty())
            .field("base_url", &state.base_url)
            .field("cached_entries", &state.cache.len())
            .finish_non_exhaustive()
    }
}

impl Default for FunStatClient {
    fn default() -> Self {
        Self::new()
    }
}

impl FunStatClient {
    /// Creates a disabled [`FunStatClient`] with default base URL and empty cache.
    pub fn new() -> Self {
        crate::runtime::ensure_rustls_provider();
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            state: Mutex::new(FunStatState {
                enabled: false,
                jwt: String::new(),
                key_fingerprint: None,
                base_url: DEFAULT_FUNSTAT_BASE_URL.to_owned(),
                balance: None,
                cache: HashMap::new(),
            }),
        }
    }

    /// Updates `funStatEnabled`, JWT token, and optional base URL (clearing cache if JWT changed).
    pub fn configure(&self, enabled: ToggleState, jwt: &str, base_url: &str) {
        let mut guard = self.state.lock();
        let next_fp = jwt_fingerprint(jwt);
        let next_base = normalize_base_url(base_url);
        if guard.key_fingerprint != next_fp || guard.base_url != next_base {
            guard.cache.clear();
            guard.balance = None;
            guard.key_fingerprint = next_fp;
        }
        guard.enabled = enabled.is_enabled();
        jwt.trim().clone_into(&mut guard.jwt);
        guard.base_url = next_base;
    }

    /// Returns cached credit balance, if known.
    pub fn last_balance(&self) -> Option<f64> {
        self.state.lock().balance
    }

    /// Returns the number of cached entries currently held.
    pub fn cache_len(&self) -> usize {
        self.state.lock().cache.len()
    }

    /// Clears all cached `FunStat` responses.
    pub fn clear_cache(&self) {
        self.state.lock().cache.clear();
    }

    /// Exports non-expired cache entries (`<= 8 MiB` per entry) as JSON (`luxury_funstat_cache.json`).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Serialization`] on JSON serialization failure.
    pub fn export_cache_json(&self, now_ms: i64) -> Result<Vec<u8>, CoreError> {
        let guard = self.state.lock();
        let mut entries = BTreeMap::new();
        for (k, v) in &guard.cache {
            if v.expires_at_ms > now_ms && v.body.len() <= MAX_FUNSTAT_ENTRY_BYTES {
                entries.insert(k.clone(), v.clone());
            }
        }
        let doc = PersistedFunStatCache {
            version: CACHE_SCHEMA_VERSION,
            key_fingerprint: guard.key_fingerprint.clone(),
            balance: guard.balance,
            entries,
        };
        Ok(serde_json::to_vec_pretty(&doc)?)
    }

    /// Loads persisted cache entries, discarding stale TTL rows, oversized rows, or mismatched JWTs.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Serialization`] if `raw_json` is malformed JSON.
    pub fn load_cache_json(&self, raw_json: &[u8], now_ms: i64) -> Result<usize, CoreError> {
        let parsed: PersistedFunStatCache = serde_json::from_slice(raw_json)?;
        if parsed.version != CACHE_SCHEMA_VERSION {
            return Ok(0);
        }
        let mut guard = self.state.lock();
        if let Some(stored_fp) = &parsed.key_fingerprint
            && guard.key_fingerprint.as_ref() != Some(stored_fp)
        {
            return Ok(0);
        }
        guard.balance = parsed.balance;
        let mut loaded = 0_usize;
        for (k, entry) in parsed.entries {
            if entry.expires_at_ms > now_ms
                && !entry.body.is_empty()
                && entry.body.len() <= MAX_FUNSTAT_ENTRY_BYTES
                && guard.cache.len() < MAX_FUNSTAT_CACHE_ENTRIES
            {
                guard.cache.insert(k, entry);
                loaded = loaded.saturating_add(1);
            }
        }
        Ok(loaded)
    }

    /// Executes a `FunStat` API request when `funStatEnabled` is on and JWT is set.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] when disabled or missing JWT, or [`CoreError::Network`] on HTTP errors.
    pub async fn fetch(
        &self,
        endpoint: &FunStatEndpoint,
        mode: CacheMode,
        clock: &dyn ClockPort,
    ) -> Result<FunStatResponse, CoreError> {
        let now_ms = clock.now_unix_secs().saturating_mul(1000);
        let path_and_query = endpoint.path_and_query();
        let (base_url, jwt, cache_key) = {
            let guard = self.state.lock();
            if !guard.enabled || guard.jwt.is_empty() {
                return Err(CoreError::Domain(DomainError::Unsupported {
                    reason: "FunStat requires funStatEnabled and a non-empty JWT API key",
                }));
            }
            let cache_key = format!("{}{}", guard.base_url, path_and_query);
            if mode == CacheMode::PreferCache
                && let Some(hit) = guard.cache.get(&cache_key)
                && hit.expires_at_ms > now_ms
            {
                let json: Value = serde_json::from_str(&hit.body)?;
                return Ok(FunStatResponse {
                    http_status: hit.http_status,
                    request_cost: extract_meta_num(&json, "request_cost"),
                    current_balance: extract_meta_num(&json, "current_balance"),
                    json,
                    from_cache: true,
                });
            }
            (guard.base_url.clone(), guard.jwt.clone(), cache_key)
        };

        let url = format!("{base_url}{path_and_query}");
        let resp = self
            .http
            .get(&url)
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {jwt}"))
            .send()
            .await
            .map_err(|err| CoreError::Network {
                service: "funstat",
                detail: err.to_string(),
            })?;

        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|err| CoreError::Network {
            service: "funstat",
            detail: err.to_string(),
        })?;
        let body_str = String::from_utf8(bytes.to_vec()).map_err(|err| CoreError::Network {
            service: "funstat",
            detail: format!("non-UTF8 response: {err}"),
        })?;
        if !(200..300).contains(&status) {
            return Err(CoreError::Network {
                service: "funstat",
                detail: format!("FunStat HTTP {status}"),
            });
        }
        let json: Value = serde_json::from_str(&body_str)?;
        let success_flag = json.get("success").and_then(Value::as_bool).unwrap_or(true);
        let current_balance = extract_meta_num(&json, "current_balance");
        let request_cost = extract_meta_num(&json, "request_cost");

        let ttl_ms = endpoint.cache_ttl_ms();
        let mut guard = self.state.lock();
        if let Some(bal) = current_balance {
            guard.balance = Some(bal);
        }
        if success_flag && body_str.len() <= MAX_FUNSTAT_ENTRY_BYTES && ttl_ms > 0 {
            if guard.cache.len() >= MAX_FUNSTAT_CACHE_ENTRIES
                && !guard.cache.contains_key(&cache_key)
                && let Some(oldest_key) = guard
                    .cache
                    .iter()
                    .min_by_key(|(_, entry)| entry.fetched_at_ms)
                    .map(|(k, _)| k.clone())
            {
                guard.cache.remove(&oldest_key);
            }
            guard.cache.insert(
                cache_key,
                FunStatCacheEntry {
                    body: body_str,
                    http_status: status,
                    fetched_at_ms: now_ms,
                    expires_at_ms: now_ms.saturating_add(ttl_ms),
                },
            );
        }

        Ok(FunStatResponse {
            http_status: status,
            json,
            request_cost,
            current_balance,
            from_cache: false,
        })
    }
}

fn extract_meta_num(doc: &Value, key: &str) -> Option<f64> {
    doc.get(key).and_then(Value::as_f64).or_else(|| {
        doc.get("meta")
            .and_then(|m| m.get(key))
            .and_then(Value::as_f64)
    })
}
