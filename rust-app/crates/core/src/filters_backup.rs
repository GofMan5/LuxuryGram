//! JSON v2 filter backup import/export and `dpaste.com` publishing.

use std::collections::BTreeMap;
use std::time::Duration;

use foldhash::{HashMap, HashMapExt};
use luxurygram_domain::{PeerId, RegexFilterSpec};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Supported filter backup JSON format version.
pub const FILTER_BACKUP_VERSION: u32 = 2;

/// Maximum serialized filter backup payload size (`4 MiB`).
pub const MAX_FILTER_BACKUP_BYTES: usize = 4 * 1024 * 1024;

/// Maximum entries allowed per collection inside an imported JSON v2 backup.
pub const MAX_FILTER_BACKUP_ENTRIES: usize = 4096;

/// Maximum character length permitted for a single filter pattern.
pub const MAX_PATTERN_CHARS: usize = 1024;

const DPASTE_ENDPOINT: &str = "https://dpaste.com/api/v2/";
const NETWORK_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonFilterEntry {
    id: String,
    dialog_id: Option<i64>,
    text: String,
    case_insensitive: bool,
    reversed: bool,
    enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonExclusionEntry {
    dialog_id: i64,
    filter_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonFilterBackupV2 {
    version: u32,
    #[serde(default)]
    filters: Vec<JsonFilterEntry>,
    #[serde(default)]
    exclusions: Vec<JsonExclusionEntry>,
    #[serde(default)]
    remove_filters_by_id: Option<Vec<String>>,
    #[serde(default)]
    remove_exclusions: Option<Vec<JsonExclusionEntry>>,
    #[serde(default)]
    peers: BTreeMap<String, String>,
}

/// Summary of rejected patterns encountered during JSON v2 import.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportRejections {
    /// Count of skipped malformed or oversized rules.
    pub count: usize,
    /// First offending pattern snippet (truncated to 64 chars) if any.
    pub first_reason: Option<String>,
}

/// Computed diff produced by importing a JSON v2 backup against existing rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterImportOutcome {
    /// Resulting merged filter rule table.
    pub merged_filters: Vec<RegexFilterSpec>,
    /// Peer username hints from `peers` awaiting resolution if not cached locally.
    pub peer_hints: Vec<(PeerId, String)>,
    /// Newly added filter IDs.
    pub added_count: usize,
    /// Existing filter IDs updated by the backup.
    pub updated_count: usize,
    /// Removed filter IDs.
    pub removed_count: usize,
    /// Validation rejections skipped cleanly during import.
    pub rejections: ImportRejections,
}

/// Formats a numeric `u64` filter ID as a deterministic 32-hex-digit hyphenated UUID string.
pub fn format_filter_uuid(id: u64) -> String {
    let hex = format!("{id:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Parses a hyphenated or bare 32-hex-digit UUID string back into a `u64` filter ID.
pub fn parse_filter_uuid(raw: &str) -> Option<u64> {
    let clean: String = raw.chars().filter(|&ch| ch != '-').collect();
    if clean.len() != 32 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let tail = &clean[16..32];
    u64::from_str_radix(tail, 16)
        .ok()
        .or_else(|| u64::from_str_radix(&clean[0..16], 16).ok())
}

/// Exports the active filter rules (plus per-rule `excluded_dialogs`) as JSON v2 bytes.
///
/// # Errors
///
/// Returns [`CoreError::Serialization`] or [`CoreError::Filter`] if payload exceeds `4 MiB`.
pub fn export_filters_json_v2<S: std::hash::BuildHasher>(
    filters: &[RegexFilterSpec],
    peer_usernames: &std::collections::HashMap<PeerId, String, S>,
) -> Result<String, CoreError> {
    let mut json_filters = Vec::with_capacity(filters.len());
    let mut json_exclusions = Vec::new();
    let mut peers = BTreeMap::new();

    for spec in filters {
        let uuid = format_filter_uuid(spec.id);
        json_filters.push(JsonFilterEntry {
            id: uuid.clone(),
            dialog_id: spec.dialog_scope.map(PeerId::get),
            text: spec.pattern.clone(),
            case_insensitive: spec.case_insensitive,
            reversed: spec.reversed,
            enabled: spec.enabled,
        });
        for &excl_peer in &spec.excluded_dialogs {
            json_exclusions.push(JsonExclusionEntry {
                dialog_id: excl_peer.get(),
                filter_id: uuid.clone(),
            });
        }
        if let Some(peer) = spec.dialog_scope
            && let Some(username) = peer_usernames.get(&peer)
            && !username.is_empty()
        {
            peers.insert(peer.get().to_string(), username.clone());
        }
    }

    let doc = JsonFilterBackupV2 {
        version: FILTER_BACKUP_VERSION,
        filters: json_filters,
        exclusions: json_exclusions,
        remove_filters_by_id: None,
        remove_exclusions: None,
        peers,
    };

    let text = serde_json::to_string_pretty(&doc)?;
    if text.len() > MAX_FILTER_BACKUP_BYTES {
        return Err(CoreError::Filter(
            "exported filter backup exceeds 4 MiB limit".to_owned(),
        ));
    }
    Ok(text)
}

/// Parses and validates a JSON v2 backup, computing the merged rule table using `validator`.
///
/// # Errors
///
/// Returns [`CoreError::Filter`] if the JSON exceeds `4 MiB`, has `version > 2`, exceeds
/// `4096` entries per section, or fails JSON syntax.
pub fn import_filters_json_v2<F>(
    raw_json: &[u8],
    existing: &[RegexFilterSpec],
    validator: F,
) -> Result<FilterImportOutcome, CoreError>
where
    F: Fn(&RegexFilterSpec) -> bool,
{
    if raw_json.len() > MAX_FILTER_BACKUP_BYTES {
        return Err(CoreError::Filter(
            "filter backup exceeds 4 MiB limit".to_owned(),
        ));
    }
    let backup: JsonFilterBackupV2 = serde_json::from_slice(raw_json)?;
    if backup.version > FILTER_BACKUP_VERSION {
        return Err(CoreError::Filter(format!(
            "unsupported filter backup version {}",
            backup.version
        )));
    }
    if backup.filters.len() > MAX_FILTER_BACKUP_ENTRIES
        || backup.exclusions.len() > MAX_FILTER_BACKUP_ENTRIES
        || backup
            .remove_filters_by_id
            .as_ref()
            .is_some_and(|v| v.len() > MAX_FILTER_BACKUP_ENTRIES)
        || backup
            .remove_exclusions
            .as_ref()
            .is_some_and(|v| v.len() > MAX_FILTER_BACKUP_ENTRIES)
        || backup.peers.len() > MAX_FILTER_BACKUP_ENTRIES
    {
        return Err(CoreError::Filter(
            "filter backup exceeds 4096-entry limit".to_owned(),
        ));
    }

    let mut by_id: HashMap<u64, RegexFilterSpec> = HashMap::with_capacity(existing.len());
    for spec in existing {
        by_id.insert(spec.id, spec.clone());
    }

    let mut outcome = FilterImportOutcome::default();
    for entry in backup.filters {
        import_filter_entry(entry, &validator, &mut by_id, &mut outcome)?;
    }

    if let Some(removals) = backup.remove_filters_by_id {
        for raw_id in removals {
            if let Some(id) = parse_filter_uuid(&raw_id)
                && by_id.remove(&id).is_some()
            {
                outcome.removed_count = outcome.removed_count.saturating_add(1);
            }
        }
    }

    for excl in backup.exclusions {
        if let Some(filter_id) = parse_filter_uuid(&excl.filter_id)
            && let Ok(peer) = PeerId::try_new(excl.dialog_id)
            && let Some(spec) = by_id.get_mut(&filter_id)
            && !spec.excluded_dialogs.contains(&peer)
        {
            spec.excluded_dialogs.push(peer);
        }
    }

    if let Some(remove_excl) = backup.remove_exclusions {
        for excl in remove_excl {
            if let Some(filter_id) = parse_filter_uuid(&excl.filter_id)
                && let Ok(peer) = PeerId::try_new(excl.dialog_id)
                && let Some(spec) = by_id.get_mut(&filter_id)
            {
                spec.excluded_dialogs.retain(|&p| p != peer);
            }
        }
    }

    let mut merged: Vec<RegexFilterSpec> = by_id.into_values().collect();
    merged.sort_by_key(|s| s.id);
    outcome.merged_filters = merged;

    for (raw_peer, hint) in backup.peers {
        if let Ok(raw_id) = raw_peer.parse::<i64>()
            && let Ok(peer) = PeerId::try_new(raw_id)
        {
            outcome.peer_hints.push((peer, hint));
        }
    }

    Ok(outcome)
}

fn import_filter_entry<F: Fn(&RegexFilterSpec) -> bool>(
    entry: JsonFilterEntry,
    validator: &F,
    by_id: &mut HashMap<u64, RegexFilterSpec>,
    outcome: &mut FilterImportOutcome,
) -> Result<(), CoreError> {
    let Some(id) = parse_filter_uuid(&entry.id) else {
        return Ok(());
    };
    if entry.text.is_empty() {
        return Ok(());
    }
    if entry.text.chars().count() > MAX_PATTERN_CHARS {
        record_rejection(&mut outcome.rejections, "pattern too long", &entry.text);
        return Ok(());
    }
    let dialog_scope = match entry.dialog_id {
        Some(raw) => Some(PeerId::try_new(raw).map_err(CoreError::Domain)?),
        None => None,
    };
    let candidate = RegexFilterSpec {
        id,
        dialog_scope,
        pattern: entry.text,
        case_insensitive: entry.case_insensitive,
        reversed: entry.reversed,
        enabled: entry.enabled,
        excluded_dialogs: Vec::new(),
    };
    if !validator(&candidate) {
        record_rejection(
            &mut outcome.rejections,
            "invalid regex pattern",
            &candidate.pattern,
        );
        return Ok(());
    }

    if let Some(prev) = by_id.get_mut(&id) {
        if *prev != candidate {
            let kept_exclusions = std::mem::take(&mut prev.excluded_dialogs);
            let mut updated = candidate;
            updated.excluded_dialogs = kept_exclusions;
            *prev = updated;
            outcome.updated_count = outcome.updated_count.saturating_add(1);
        }
    } else {
        by_id.insert(id, candidate);
        outcome.added_count = outcome.added_count.saturating_add(1);
    }
    Ok(())
}

fn record_rejection(rejections: &mut ImportRejections, label: &str, pattern: &str) {
    rejections.count = rejections.count.saturating_add(1);
    if rejections.first_reason.is_none() {
        let preview: String = pattern.chars().take(64).collect();
        rejections.first_reason = Some(format!("{label}: {preview}"));
    }
}

/// Publishes JSON v2 filter backup to `dpaste.com` (or custom endpoint) and returns the `.txt` URL.
///
/// # Errors
///
/// Returns [`CoreError::Network`] or [`CoreError::Filter`] on size limit or HTTP failure.
pub async fn publish_to_dpaste(
    client: &reqwest::Client,
    endpoint_override: Option<&str>,
    json_payload: &str,
) -> Result<String, CoreError> {
    if json_payload.len() > MAX_FILTER_BACKUP_BYTES {
        return Err(CoreError::Filter(
            "filter backup exceeds 4 MiB publish limit".to_owned(),
        ));
    }
    let target = endpoint_override.unwrap_or(DPASTE_ENDPOINT);
    crate::runtime::ensure_rustls_provider();
    let no_redirect = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(NETWORK_TIMEOUT)
        .build()
        .unwrap_or_else(|_| client.clone());

    let encoded = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("content", json_payload),
            ("syntax", "json"),
            ("title", "LuxuryGram Filters"),
        ])
        .finish();
    let resp = no_redirect
        .post(target)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(encoded)
        .send()
        .await
        .map_err(|err| CoreError::Network {
            service: "dpaste",
            detail: err.to_string(),
        })?;

    if let Some(location) = resp.headers().get(reqwest::header::LOCATION)
        && let Ok(loc_str) = location.to_str()
    {
        return Ok(format!("{loc_str}.txt"));
    }
    let body = resp.text().await.map_err(|err| CoreError::Network {
        service: "dpaste",
        detail: err.to_string(),
    })?;
    let trimmed = body.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Ok(format!("{trimmed}.txt"))
    } else {
        Err(CoreError::Network {
            service: "dpaste",
            detail: "missing Location redirect from dpaste".to_owned(),
        })
    }
}
