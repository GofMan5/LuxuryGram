//! DNS-over-HTTPS JSON resolution and bounded `512`-entry TTL cache for `WebAppLoopbackProxy`.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use luxurygram_domain::ToggleState;
use parking_lot::Mutex;
use serde::Deserialize;
use url::Url;

use crate::webapp_proxy::{
    DOH_TIMEOUT_MS, MAX_DNS_CACHE_ENTRIES, MAX_DNS_TTL_SECS, MIN_DNS_TTL_SECS, WebAppProxyConfig,
    builtin_fallback_ip,
};
use crate::webapp_proxy_tunnel::ProxyAbort;

#[derive(Debug, Clone)]
struct DnsCacheEntry {
    ips: Vec<IpAddr>,
    expires_at: Instant,
}

/// Bounded (`512` entries, `30s..=300s` TTL) DNS resolution cache shared across tunnel tasks.
#[derive(Debug, Default)]
pub struct DnsCache {
    entries: HashMap<String, DnsCacheEntry>,
    order: VecDeque<String>,
}

impl DnsCache {
    /// Returns the number of cached entries currently held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the DNS cache has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up fresh cached IP addresses for `host`, pruning expired entries.
    #[must_use]
    pub fn get_fresh(&mut self, host: &str, now: Instant) -> Option<Vec<IpAddr>> {
        let key = host.to_ascii_lowercase();
        let entry = self.entries.get(&key)?;
        if entry.expires_at <= now {
            self.entries.remove(&key);
            return None;
        }
        Some(entry.ips.clone())
    }

    /// Inserts resolved IPs into the cache with TTL clamped to `30s..=300s`.
    pub fn insert(&mut self, host: &str, ips: Vec<IpAddr>, ttl_secs: u64, now: Instant) {
        if ips.is_empty() {
            return;
        }
        let clamped_ttl = ttl_secs.clamp(MIN_DNS_TTL_SECS, MAX_DNS_TTL_SECS);
        let key = host.to_ascii_lowercase();
        if !self.entries.contains_key(&key) {
            while self.entries.len() >= MAX_DNS_CACHE_ENTRIES {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.entries.remove(&oldest);
            }
            self.order.push_back(key.clone());
        }
        self.entries.insert(
            key,
            DnsCacheEntry {
                ips,
                expires_at: now + Duration::from_secs(clamped_ttl),
            },
        );
    }
}

#[derive(Debug, Deserialize)]
struct DohAnswer {
    #[serde(rename = "type")]
    record_type: u16,
    #[serde(rename = "TTL")]
    ttl: Option<u64>,
    data: String,
}

#[derive(Debug, Deserialize)]
struct DohJsonResponse {
    #[serde(rename = "Status")]
    status: i32,
    #[serde(rename = "Answer")]
    answer: Option<Vec<DohAnswer>>,
}

pub(crate) async fn resolve_ips(
    host: &str,
    port: u16,
    config: &WebAppProxyConfig,
    dns_cache: &Arc<Mutex<DnsCache>>,
    http_client: &reqwest::Client,
) -> Result<Vec<IpAddr>, ProxyAbort> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![ip]);
    }
    if let Some(cached) = dns_cache.lock().get_fresh(host, Instant::now()) {
        return Ok(cached);
    }
    if config.doh_enabled == ToggleState::Enabled
        && !config.doh_endpoint.trim().is_empty()
        && let Ok((ips, ttl)) = query_doh_a(http_client, &config.doh_endpoint, host).await
    {
        dns_cache
            .lock()
            .insert(host, ips.clone(), ttl, Instant::now());
        return Ok(ips);
    }
    if let Ok(Ok(addrs)) = tokio::time::timeout(
        Duration::from_millis(DOH_TIMEOUT_MS),
        tokio::net::lookup_host((host, port)),
    )
    .await
    {
        let ips: Vec<IpAddr> = addrs.map(|addr| addr.ip()).collect();
        if !ips.is_empty() {
            dns_cache
                .lock()
                .insert(host, ips.clone(), MIN_DNS_TTL_SECS, Instant::now());
            return Ok(ips);
        }
    }
    if let Some(fallback) = builtin_fallback_ip(host) {
        return Ok(vec![fallback]);
    }
    Err(ProxyAbort::Failed)
}

async fn query_doh_a(
    client: &reqwest::Client,
    endpoint: &str,
    host: &str,
) -> Result<(Vec<IpAddr>, u64), ProxyAbort> {
    let mut url = Url::parse(endpoint).map_err(|_| ProxyAbort::Failed)?;
    url.query_pairs_mut()
        .append_pair("name", host)
        .append_pair("type", "A");
    let resp = client
        .get(url)
        .header("Accept", "application/dns-json")
        .send()
        .await
        .map_err(|_| ProxyAbort::Failed)?;
    let parsed: DohJsonResponse = resp.json().await.map_err(|_| ProxyAbort::Failed)?;
    if parsed.status != 0 {
        return Err(ProxyAbort::Failed);
    }
    let mut ips = Vec::new();
    let mut min_ttl = MAX_DNS_TTL_SECS;
    for ans in parsed.answer.unwrap_or_default() {
        if ans.record_type == 1
            && let Ok(ip) = ans.data.parse::<IpAddr>()
        {
            ips.push(ip);
            if let Some(ttl) = ans.ttl {
                min_ttl = min_ttl.min(ttl);
            }
        }
    }
    if ips.is_empty() {
        Err(ProxyAbort::Failed)
    } else {
        Ok((ips, min_ttl))
    }
}
