//! Download queue management, settings JSON backup/import, and preview PNG helpers.

use std::io::Cursor;
use std::sync::Arc;

use bytes::Bytes;
use compact_str::CompactString;
use image::{ImageFormat, Rgba, RgbaImage};
use luxurygram_domain::{
    AccountId, CoreEvent, DownloadCategory, DownloadItemSnapshot, DownloadScope, DownloadStatus,
    DownloadsSnapshot, FullMsgId, GeneralToggles, LuxurySettings, MediaAttachmentKind, MediaMeta,
    PeerId, SendSoundOverride, ToggleState, TopicId, TransportTransferProgress,
};

use crate::engine::{EngineState, configure_filters_from_settings};
use crate::engine_media_ops::{is_receive_only_blocked, sync_receive_only_transport};
use crate::engine_ops::sync_webapp_proxy;
use crate::engine_preview::proxy_to_webapp_config;
use crate::palette::AdaptivePaletteQuantizer;

/// Manages download queue filtering, progress updates, and completed media cache entries.
#[derive(Debug, Clone, Default)]
pub(crate) struct DownloadsManager {
    category: DownloadCategory,
    scope: DownloadScope,
    items: Vec<DownloadItemSnapshot>,
}

impl DownloadsManager {
    pub(crate) fn seed_items(&mut self, items: Vec<DownloadItemSnapshot>) {
        self.items = items;
    }

    pub(crate) const fn set_category(&mut self, category: DownloadCategory) {
        self.category = category;
    }

    pub(crate) const fn set_scope(&mut self, scope: DownloadScope) {
        self.scope = scope;
    }

    pub(crate) fn enqueue_start(
        &mut self,
        id: FullMsgId,
        account: AccountId,
        category: DownloadCategory,
        meta: Option<&MediaMeta>,
        now_unix: i64,
    ) {
        let resolved_category = if category == DownloadCategory::All {
            meta.map_or(DownloadCategory::Other, |m| category_from_kind(m.kind))
        } else {
            category
        };
        let file_name = meta
            .and_then(|m| m.file_name.clone())
            .unwrap_or_else(|| CompactString::from(format!("media_{}", id.msg.get())));
        let mime_type = meta
            .and_then(|m| m.mime_type.clone())
            .unwrap_or_else(|| CompactString::const_new("application/octet-stream"));
        let total_bytes = meta.and_then(|m| m.size_bytes).unwrap_or(0);

        if let Some(existing) = self.items.iter_mut().find(|item| item.id == id) {
            existing.account = account;
            existing.category = resolved_category;
            existing.status = DownloadStatus::Downloading;
            existing.downloaded_bytes = 0;
            existing.total_bytes = existing.total_bytes.max(total_bytes);
            existing.timestamp_unix = now_unix;
        } else {
            self.items.insert(
                0,
                DownloadItemSnapshot {
                    id,
                    account,
                    category: resolved_category,
                    file_name,
                    mime_type,
                    total_bytes,
                    downloaded_bytes: 0,
                    status: DownloadStatus::Downloading,
                    local_path: None,
                    timestamp_unix: now_unix,
                },
            );
        }
    }

    pub(crate) fn apply_progress(&mut self, prog: TransportTransferProgress) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == prog.id) {
            item.downloaded_bytes = prog.bytes_done;
            if let Some(total) = prog.bytes_total {
                item.total_bytes = total;
            }
            item.status = DownloadStatus::Downloading;
        }
    }

    pub(crate) fn mark_completed(
        &mut self,
        id: FullMsgId,
        byte_len: u64,
        local_path: Option<String>,
        file_name: Option<CompactString>,
        mime_type: Option<CompactString>,
    ) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            if let Some(name) = file_name {
                item.file_name = name;
            }
            if let Some(mime) = mime_type {
                item.mime_type = mime;
            }
            item.total_bytes = item.total_bytes.max(byte_len);
            item.downloaded_bytes = byte_len;
            item.local_path = local_path;
            item.status = DownloadStatus::Completed;
        }
    }

    pub(crate) fn mark_failed(&mut self, id: FullMsgId) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.status = DownloadStatus::Failed;
        }
    }

    pub(crate) fn purge_item(&mut self, id: FullMsgId) {
        self.items.retain(|item| item.id != id);
    }

    pub(crate) fn snapshot(&self, active_account: Option<AccountId>) -> DownloadsSnapshot {
        let filtered: Vec<DownloadItemSnapshot> = self
            .items
            .iter()
            .filter(|item| {
                let scope_ok = match self.scope {
                    DownloadScope::ActiveAccount => {
                        active_account.is_none_or(|acc| item.account == acc)
                    }
                    _ => true,
                };
                let cat_ok =
                    self.category == DownloadCategory::All || item.category == self.category;
                scope_ok && cat_ok
            })
            .cloned()
            .collect();
        DownloadsSnapshot {
            category: self.category,
            scope: self.scope,
            items: Arc::from(filtered),
        }
    }
}

const fn category_from_kind(kind: MediaAttachmentKind) -> DownloadCategory {
    match kind {
        MediaAttachmentKind::Photo => DownloadCategory::Compressed,
        MediaAttachmentKind::Voice => DownloadCategory::Music,
        MediaAttachmentKind::Video | MediaAttachmentKind::VideoNote => DownloadCategory::Video,
        _ => DownloadCategory::Other,
    }
}

pub(crate) fn handle_export_settings_backup(state: &mut EngineState, path: Option<&str>) {
    match serde_json::to_string_pretty(&state.settings) {
        Ok(json) => {
            if let Some(target_path) = path
                && let Err(err) = std::fs::write(target_path, json.as_bytes())
            {
                state.emit_error(&err);
            }
            if state
                .settings
                .general
                .contains(GeneralToggles::AUTO_BACKUP_SETTINGS_TO_SAVED)
                && let Some(acc) = state.accounts.active_account()
                && !is_receive_only_blocked(state, "auto-backup to Saved Messages")
                && let Ok(self_peer) = PeerId::try_new(acc.get())
            {
                let summary = format!("LuxuryGram settings backup ({} bytes)", json.len());
                let _ =
                    state
                        .pools
                        .tokio_handle()
                        .block_on(state.ports.transport.send_text_message(
                            acc,
                            self_peer,
                            TopicId::NONE,
                            &summary,
                            None,
                            SendSoundOverride::ForceSilent,
                            None,
                        ));
            }
            state
                .publisher
                .emit(CoreEvent::SettingsBackupReady { json });
            state.emit_toast(CompactString::const_new("Settings backup exported"));
        }
        Err(err) => state.emit_error(&err),
    }
}

pub(crate) fn handle_import_settings_backup(
    state: &mut EngineState,
    path: Option<String>,
    raw_json: Option<String>,
) {
    let source = if let Some(inline) = raw_json {
        Ok(inline)
    } else if let Some(file_path) = path {
        std::fs::read_to_string(file_path).map_err(|err| err.to_string())
    } else {
        Err("settings backup requires either path or raw_json".to_owned())
    };
    let json_text = match source {
        Ok(text) => text,
        Err(err) => {
            state.emit_error(&err);
            return;
        }
    };
    let parsed: LuxurySettings = match serde_json::from_str(&json_text) {
        Ok(cfg) => cfg,
        Err(err) => {
            state.emit_error(&err);
            return;
        }
    };
    if let Err(err) = parsed.validate() {
        state.emit_error(&err);
        return;
    }
    state.ghost.replace_config(parsed.ghost.clone());
    configure_filters_from_settings(&mut state.filters, &parsed);
    sync_webapp_proxy(state, &parsed);
    sync_receive_only_transport(state, &parsed);
    let remember_all = if parsed
        .general
        .contains(GeneralToggles::REMEMBER_ALL_PLAYBACK_POSITIONS)
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    state.player.set_remember_all(remember_all);
    let proxy = parsed.proxy.clone();
    let ws_mode = parsed.ws_transport_mode;
    let _ = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.configure_network(proxy, ws_mode));
    if let Some(wp) = &state.webapp_proxy {
        wp.update_config(proxy_to_webapp_config(&parsed));
    }
    state.locale_overridden = true;
    state.settings = parsed;
    state.persist_settings();
    state.emit_toast(CompactString::const_new("Settings backup imported"));
}

/// Generates a compact deterministic gradient PNG image for preview thumbnails & cover art.
#[must_use]
pub(crate) fn build_tiny_preview_png(
    width: u32,
    height: u32,
    rgb_top: [u8; 3],
    rgb_bot: [u8; 3],
) -> Bytes {
    let px_width = width.max(4);
    let px_height = height.max(4);
    let mut img = RgbaImage::new(px_width, px_height);
    let denom = px_height.saturating_sub(1).max(1);
    for row in 0..px_height {
        let inv = denom.saturating_sub(row);
        let red = u8::try_from((u32::from(rgb_top[0]) * inv + u32::from(rgb_bot[0]) * row) / denom)
            .unwrap_or(rgb_top[0]);
        let green =
            u8::try_from((u32::from(rgb_top[1]) * inv + u32::from(rgb_bot[1]) * row) / denom)
                .unwrap_or(rgb_top[1]);
        let blue =
            u8::try_from((u32::from(rgb_top[2]) * inv + u32::from(rgb_bot[2]) * row) / denom)
                .unwrap_or(rgb_top[2]);
        for col in 0..px_width {
            img.put_pixel(col, row, Rgba([red, green, blue, 255]));
        }
    }
    let mut buf = Vec::new();
    let mut cursor = Cursor::new(&mut buf);
    let _ = img.write_to(&mut cursor, ImageFormat::Png);
    Bytes::from(buf)
}

#[must_use]
pub(crate) fn extract_accent_rgb(encoded_cover: &[u8]) -> Option<u32> {
    let palette = AdaptivePaletteQuantizer::default()
        .from_encoded_bytes(encoded_cover)
        .ok()?;
    let swatch = palette
        .vibrant
        .or(palette.light_vibrant)
        .or(palette.dominant)?;
    Some(swatch.argb & 0x00FF_FFFF)
}
