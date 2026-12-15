//! Multi-provider message translator (`Telegram`/`Google`/`Yandex`/`Native`) with 500-entry LRU.

use core::fmt;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use foldhash::{HashMap, HashMapExt};
use luxurygram_domain::{BoxFuture, DomainError, EntitySpan, TranslatorPort, TranslatorProvider};
use parking_lot::Mutex;
use serde_json::Value;

use crate::error::CoreError;

/// Maximum entries retained in the translation LRU cache (`500`).
pub const MAX_TRANSLATION_CACHE: usize = 500;

/// Maximum translation HTTP payload size (`4 MiB`).
pub const MAX_TRANSLATION_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

const DEFAULT_GOOGLE_URL: &str = "https://translate-pa.googleapis.com/v1/translateHtml";
const DEFAULT_YANDEX_URL: &str = "https://translate.yandex.net/api/v1/tr.json/translate";
const GOOGLE_WEB_KEY: &str = "AIzaSyATBXajvzQLTDHEQbcpq0Ihe0vWDHmO520";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Optional RPC callback for built-in Telegram server translation.
pub trait TelegramTranslateDelegate: Send + Sync {
    /// Translates `text` into `target_lang` via Telegram `MTProto` RPC.
    fn translate_telegram<'a>(
        &'a self,
        target_lang: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<String, DomainError>>;
}

/// Optional OS-native translation callback (e.g. Windows/macOS local translation API).
pub trait NativeTranslateDelegate: Send + Sync {
    /// Translates `text` into `target_lang` via OS-native APIs.
    fn translate_native<'a>(
        &'a self,
        target_lang: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<String, DomainError>>;
}

/// Configurable HTTP endpoints for `Google` and `Yandex` translation providers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslatorEndpoints {
    /// Google `translateHtml` endpoint URL.
    pub google_url: String,
    /// Yandex `tr.json/translate` endpoint URL.
    pub yandex_url: String,
}

impl Default for TranslatorEndpoints {
    fn default() -> Self {
        Self {
            google_url: DEFAULT_GOOGLE_URL.to_owned(),
            yandex_url: DEFAULT_YANDEX_URL.to_owned(),
        }
    }
}

#[derive(Debug, Default)]
struct LruTranslationCache {
    capacity: usize,
    order: VecDeque<[u8; 32]>,
    entries: HashMap<[u8; 32], String>,
}

impl LruTranslationCache {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            order: VecDeque::with_capacity(capacity.max(1)),
            entries: HashMap::with_capacity(capacity.max(1)),
        }
    }

    fn get(&mut self, key: &[u8; 32]) -> Option<String> {
        let val = self.entries.get(key).cloned()?;
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
            self.order.push_back(*key);
        }
        Some(val)
    }

    fn insert(&mut self, key: [u8; 32], value: String) {
        if let std::collections::hash_map::Entry::Occupied(mut entry) = self.entries.entry(key) {
            entry.insert(value);
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
                self.order.push_back(key);
            }
            return;
        }
        while self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(key);
        self.entries.insert(key, value);
    }

    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Multi-provider async translator with `500`-entry `blake3`-keyed LRU cache.
pub struct MultiTranslator {
    http: reqwest::Client,
    endpoints: TranslatorEndpoints,
    yandex_uuid: String,
    telegram: Option<Arc<dyn TelegramTranslateDelegate>>,
    native: Option<Arc<dyn NativeTranslateDelegate>>,
    cache: Mutex<LruTranslationCache>,
}

impl fmt::Debug for MultiTranslator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MultiTranslator")
            .field("endpoints", &self.endpoints)
            .field("cached_entries", &self.cache.lock().len())
            .finish_non_exhaustive()
    }
}

impl Default for MultiTranslator {
    fn default() -> Self {
        Self::new(TranslatorEndpoints::default())
    }
}

impl MultiTranslator {
    /// Creates a [`MultiTranslator`] using the provided HTTP endpoints.
    pub fn new(endpoints: TranslatorEndpoints) -> Self {
        crate::runtime::ensure_rustls_provider();
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0_u128, |d| d.as_nanos());
        let uuid_hash = blake3::hash(&nanos.to_le_bytes());
        let mut hex = String::with_capacity(32);
        for &byte in uuid_hash.as_bytes().iter().take(16) {
            use core::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
        }

        Self {
            http,
            endpoints,
            yandex_uuid: format!("{hex}-0-0"),
            telegram: None,
            native: None,
            cache: Mutex::new(LruTranslationCache::with_capacity(MAX_TRANSLATION_CACHE)),
        }
    }

    /// Attaches a Telegram `MTProto` translation delegate.
    #[must_use]
    pub fn with_telegram_delegate(mut self, delegate: Arc<dyn TelegramTranslateDelegate>) -> Self {
        self.telegram = Some(delegate);
        self
    }

    /// Attaches an OS-native translation delegate.
    #[must_use]
    pub fn with_native_delegate(mut self, delegate: Arc<dyn NativeTranslateDelegate>) -> Self {
        self.native = Some(delegate);
        self
    }

    /// Returns the number of cached translations currently held in the LRU cache.
    pub fn cache_len(&self) -> usize {
        self.cache.lock().len()
    }

    /// Computes a deterministic cache key from provider, languages, text, and entity spans.
    pub fn cache_key(
        provider: TranslatorProvider,
        source_lang: &str,
        target_lang: &str,
        text: &str,
        entities: &[EntitySpan],
    ) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        let tag: u8 = match provider {
            TranslatorProvider::Telegram => 0,
            TranslatorProvider::Google => 1,
            TranslatorProvider::Yandex => 2,
            TranslatorProvider::Native => 3,
            _ => 255,
        };
        hasher.update(&[tag]);
        hasher.update(source_lang.as_bytes());
        hasher.update(&[0]);
        hasher.update(target_lang.as_bytes());
        hasher.update(&[0]);
        hasher.update(text.as_bytes());
        for span in entities {
            hasher.update(&span.start.to_le_bytes());
            hasher.update(&span.end.to_le_bytes());
            if let Some(payload) = &span.payload {
                hasher.update(payload.as_bytes());
            }
        }
        *hasher.finalize().as_bytes()
    }

    /// Translates `text` with attached `entities` using `provider`, checking the 500-entry LRU first.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] or [`CoreError::Network`] on invalid input or provider error.
    pub async fn translate_rich(
        &self,
        provider: TranslatorProvider,
        source_lang: &str,
        target_lang: &str,
        text: &str,
        entities: &[EntitySpan],
    ) -> Result<String, CoreError> {
        let target = target_lang.trim();
        if text.trim().is_empty() || target.is_empty() {
            return Err(CoreError::Domain(DomainError::Unsupported {
                reason: "translation text and target language must be non-empty",
            }));
        }
        let source = if source_lang.trim().is_empty() {
            "auto"
        } else {
            source_lang.trim()
        };
        let key = Self::cache_key(provider, source, target, text, entities);
        if let Some(hit) = self.cache.lock().get(&key) {
            return Ok(hit);
        }

        let translated = match provider {
            TranslatorProvider::Google => self.translate_google(source, target, text).await?,
            TranslatorProvider::Yandex => self.translate_yandex(target, text).await?,
            TranslatorProvider::Telegram => {
                let Some(delegate) = &self.telegram else {
                    return Err(CoreError::Domain(DomainError::Unsupported {
                        reason: "telegram translation requires active transport session",
                    }));
                };
                delegate.translate_telegram(target, text).await?
            }
            TranslatorProvider::Native => {
                let Some(delegate) = &self.native else {
                    return Err(CoreError::Domain(DomainError::Unsupported {
                        reason: "native OS translator unavailable",
                    }));
                };
                delegate.translate_native(target, text).await?
            }
            _ => {
                return Err(CoreError::Domain(DomainError::Unsupported {
                    reason: "unsupported translation provider",
                }));
            }
        };

        self.cache.lock().insert(key, translated.clone());
        Ok(translated)
    }

    async fn translate_google(
        &self,
        source_lang: &str,
        target_lang: &str,
        text: &str,
    ) -> Result<String, CoreError> {
        let payload = serde_json::json!([[[text], source_lang, target_lang], "wt_lib"]);
        let resp = self
            .http
            .post(&self.endpoints.google_url)
            .header("Content-Type", "application/json+protobuf")
            .header("Accept", "application/json")
            .header("X-Goog-Api-Key", GOOGLE_WEB_KEY)
            .json(&payload)
            .send()
            .await
            .map_err(|err| CoreError::Network {
                service: "translator",
                detail: err.to_string(),
            })?;

        if !resp.status().is_success() {
            return Err(CoreError::Network {
                service: "translator",
                detail: format!("google translate HTTP {}", resp.status()),
            });
        }
        let bytes = read_bounded_bytes(resp).await?;
        let parsed: Value = serde_json::from_slice(&bytes)?;
        let mut parts = Vec::new();
        if let Some(first) = parsed.as_array().and_then(|arr| arr.first()) {
            collect_google_strings(first, &mut parts);
        }
        let joined = parts.join(" ");
        let trimmed = joined.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Network {
                service: "translator",
                detail: "empty google translate response".to_owned(),
            });
        }
        Ok(decode_basic_html_entities(trimmed))
    }

    async fn translate_yandex(&self, target_lang: &str, text: &str) -> Result<String, CoreError> {
        let mut url =
            reqwest::Url::parse(&self.endpoints.yandex_url).map_err(|err| CoreError::Network {
                service: "translator",
                detail: err.to_string(),
            })?;
        url.query_pairs_mut()
            .append_pair("srv", "android")
            .append_pair("id", &self.yandex_uuid);

        let encoded = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([("lang", target_lang), ("text", text)])
            .finish();
        let resp = self
            .http
            .post(url)
            .header(
                "User-Agent",
                "ru.yandex.translate/21.15.4.21402814 (Xiaomi Redmi K20 Pro; Android 11)",
            )
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(encoded)
            .send()
            .await
            .map_err(|err| CoreError::Network {
                service: "translator",
                detail: err.to_string(),
            })?;

        if !resp.status().is_success() {
            return Err(CoreError::Network {
                service: "translator",
                detail: format!("yandex translate HTTP {}", resp.status()),
            });
        }
        let bytes = read_bounded_bytes(resp).await?;
        let parsed: Value = serde_json::from_slice(&bytes)?;
        let joined = parsed
            .get("text")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        if joined.trim().is_empty() {
            return Err(CoreError::Network {
                service: "translator",
                detail: "empty yandex translate response".to_owned(),
            });
        }
        Ok(decode_basic_html_entities(&joined))
    }
}

impl TranslatorPort for MultiTranslator {
    fn translate(
        &self,
        provider: TranslatorProvider,
        target_lang: &str,
        text: &str,
    ) -> BoxFuture<'_, Result<String, DomainError>> {
        let target = target_lang.to_owned();
        let body = text.to_owned();
        Box::pin(async move {
            self.translate_rich(provider, "auto", &target, &body, &[])
                .await
                .map_err(|err| match err {
                    CoreError::Domain(domain_err) => domain_err,
                    other => {
                        tracing::debug!(error = %other, "translator port call failed");
                        DomainError::Unsupported {
                            reason: "translation request failed",
                        }
                    }
                })
        })
    }
}

async fn read_bounded_bytes(resp: reqwest::Response) -> Result<Vec<u8>, CoreError> {
    if let Some(len) = resp.content_length()
        && usize::try_from(len).unwrap_or(usize::MAX) > MAX_TRANSLATION_RESPONSE_BYTES
    {
        return Err(CoreError::Network {
            service: "translator",
            detail: "translation response exceeded 4 MiB cap".to_owned(),
        });
    }
    let bytes = resp.bytes().await.map_err(|err| CoreError::Network {
        service: "translator",
        detail: err.to_string(),
    })?;
    if bytes.len() > MAX_TRANSLATION_RESPONSE_BYTES {
        return Err(CoreError::Network {
            service: "translator",
            detail: "translation response exceeded 4 MiB cap".to_owned(),
        });
    }
    Ok(bytes.to_vec())
}

fn collect_google_strings(val: &Value, out: &mut Vec<String>) {
    match val {
        Value::String(s) => out.push(s.clone()),
        Value::Array(arr) => {
            for item in arr {
                collect_google_strings(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(t) = map.get("text") {
                collect_google_strings(t, out);
            }
            if let Some(t) = map.get("trans") {
                collect_google_strings(t, out);
            }
        }
        _ => {}
    }
}

fn decode_basic_html_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}
