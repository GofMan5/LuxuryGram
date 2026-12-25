//! Issue #2 / #6 feature controllers: Player, `FunStat`, Media Viewer, and `SelectBetweenMessages`.

use std::sync::Arc;

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_domain::{
    CoreEvent, FullMsgId, FunStatSnapshot, FunStatSummaryItem, GeneralToggles, MsgId, PeerId,
    PlayerSnapshot, ToggleState, TopicId,
};
use serde_json::Value;

use crate::audio::{PlaybackCompletion, PlaybackPositionStore, should_remember_playback_position};
use crate::engine::EngineState;
use crate::engine_downloads::extract_accent_rgb;
use crate::funstat::{CacheMode, FunStatEndpoint};

/// Manages audio/voice player snapshot, saved playback positions, and cover accent color.
#[derive(Debug, Clone)]
pub(crate) struct PlayerController {
    snapshot: PlayerSnapshot,
    positions: PlaybackPositionStore,
    remember_all: ToggleState,
}

impl Default for PlayerController {
    fn default() -> Self {
        Self::new(ToggleState::Disabled)
    }
}

impl PlayerController {
    pub(crate) fn new(remember_all: ToggleState) -> Self {
        Self {
            snapshot: PlayerSnapshot::default(),
            positions: PlaybackPositionStore::default(),
            remember_all,
        }
    }

    pub(crate) fn seed_snapshot(&mut self, snap: PlayerSnapshot) {
        self.snapshot = snap;
    }

    pub(crate) fn set_remember_all(&mut self, remember_all: ToggleState) {
        self.remember_all = remember_all;
    }

    pub(crate) fn snapshot(&self) -> PlayerSnapshot {
        self.snapshot.clone()
    }

    pub(crate) fn play_message_audio(&mut self, state_inputs: PlayAudioInputs) {
        if let Some(prev_id) = self.snapshot.track_id
            && prev_id != state_inputs.id
        {
            self.positions.record_position(
                prev_id,
                self.snapshot.position_secs,
                self.snapshot.duration_secs,
                self.remember_all,
                PlaybackCompletion::InProgress,
            );
        }
        let duration = state_inputs.duration_secs.max(1);
        let resume_pos = if state_inputs.start_secs > 0 {
            state_inputs.start_secs
        } else if should_remember_playback_position(duration, self.remember_all) {
            self.positions.saved_position(state_inputs.id)
        } else {
            0
        }
        .min(duration);

        let accent = if state_inputs.adaptive_color.is_enabled() {
            state_inputs
                .cover_bytes
                .as_deref()
                .and_then(extract_accent_rgb)
        } else {
            None
        };

        self.snapshot = PlayerSnapshot {
            track_id: Some(state_inputs.id),
            track_title: state_inputs.title,
            artist: state_inputs.artist,
            duration_secs: duration,
            position_secs: resume_pos,
            is_playing: true,
            cover_bytes: state_inputs.cover_bytes,
            adaptive_accent_rgb: accent.or(self.snapshot.adaptive_accent_rgb),
        };
    }

    pub(crate) fn seek(&mut self, position_secs: u32) {
        if self.snapshot.track_id.is_none() {
            return;
        }
        let clamped = position_secs.min(self.snapshot.duration_secs);
        self.snapshot.position_secs = clamped;
        if let Some(id) = self.snapshot.track_id {
            self.positions.record_position(
                id,
                clamped,
                self.snapshot.duration_secs,
                self.remember_all,
                PlaybackCompletion::InProgress,
            );
        }
    }

    pub(crate) fn toggle_play(&mut self) -> ToggleState {
        if self.snapshot.track_id.is_none() {
            return ToggleState::Disabled;
        }
        self.snapshot.is_playing = !self.snapshot.is_playing;
        if let Some(id) = self.snapshot.track_id {
            self.positions.record_position(
                id,
                self.snapshot.position_secs,
                self.snapshot.duration_secs,
                self.remember_all,
                PlaybackCompletion::InProgress,
            );
        }
        if self.snapshot.is_playing {
            ToggleState::Enabled
        } else {
            ToggleState::Disabled
        }
    }
}

pub(crate) struct PlayAudioInputs {
    pub(crate) id: FullMsgId,
    pub(crate) title: CompactString,
    pub(crate) artist: CompactString,
    pub(crate) duration_secs: u32,
    pub(crate) start_secs: u32,
    pub(crate) cover_bytes: Option<Bytes>,
    pub(crate) adaptive_color: ToggleState,
}

pub(crate) fn handle_play_voice_or_audio(state: &mut EngineState, id: FullMsgId, start_secs: u32) {
    let rec = state.timeline.get_record(id.peer, state.active_topic, id);
    let (title, artist, duration_secs, cover_bytes) = if let Some(msg_rec) = rec {
        let meta = msg_rec.media.as_ref();
        let track_title = meta
            .and_then(|m| m.file_name.clone())
            .unwrap_or_else(|| CompactString::from(format!("Audio #{}", id.msg.get())));
        let dur = meta.and_then(|m| m.duration_secs).unwrap_or(180);
        let cover = meta.and_then(|m| m.thumbnail_bytes.clone());
        (track_title, msg_rec.sender_name, dur, cover)
    } else {
        (
            CompactString::from(format!("Track #{}", id.msg.get())),
            CompactString::const_new("LuxuryGram Player"),
            180,
            None,
        )
    };
    let adaptive = if state
        .settings
        .general
        .contains(GeneralToggles::ADAPTIVE_COVER_COLOR)
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    state.player.play_message_audio(PlayAudioInputs {
        id,
        title,
        artist,
        duration_secs,
        start_secs,
        cover_bytes,
        adaptive_color: adaptive,
    });
    if let Ok(Some(bytes)) = state
        .pools
        .tokio_handle()
        .block_on(state.ports.media_cache.get_media(id))
    {
        let _ = state
            .pools
            .tokio_handle()
            .block_on(state.ports.audio.play_audio(
                id,
                bytes,
                state.player.snapshot().position_secs,
            ));
    }
}

pub(crate) fn handle_player_seek(state: &mut EngineState, position_secs: u32) {
    state.player.seek(position_secs);
}

pub(crate) fn handle_player_toggle_play(state: &mut EngineState) {
    let now_playing = state.player.toggle_play();
    let paused = if now_playing.is_enabled() {
        ToggleState::Disabled
    } else {
        ToggleState::Enabled
    };
    let _ = state
        .pools
        .tokio_handle()
        .block_on(state.ports.audio.set_paused(paused));
}

pub(crate) fn handle_fetch_funstat(state: &mut EngineState, peer: PeerId) {
    if state.funstat.peer == Some(peer)
        && !state.funstat.history_items.is_empty()
        && state.funstat.error_summary.is_none()
    {
        return;
    }

    let endpoint = FunStatEndpoint::UserStatsMin {
        user_id: peer.get(),
    };
    let res = state
        .pools
        .tokio_handle()
        .block_on(state.funstat_client.fetch(
            &endpoint,
            CacheMode::PreferCache,
            state.ports.clock.as_ref(),
        ));
    match res {
        Ok(resp) => {
            state.funstat = funstat_snapshot_from_json(peer, &resp.json);
        }
        Err(err) => {
            state.funstat = build_local_funstat_fallback(state, peer, Some(&err.to_string()));
        }
    }
}

fn funstat_snapshot_from_json(peer: PeerId, json: &Value) -> FunStatSnapshot {
    let rep = json
        .get("reputation")
        .and_then(Value::as_str)
        .unwrap_or("Verified Profile");
    let groups = json
        .get("groups_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let msgs = json
        .get("messages_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    FunStatSnapshot {
        peer: Some(peer),
        loading: false,
        reputation_label: CompactString::from(rep),
        summary_chips: Arc::from([
            CompactString::from(format!("Groups: {groups}")),
            CompactString::from(format!("Messages: {msgs}")),
        ]),
        paid_endpoints_json: serde_json::to_string_pretty(json).ok(),
        history_items: Arc::from([FunStatSummaryItem {
            label: CompactString::const_new("API Status"),
            value: CompactString::const_new("Live FunStat Data"),
            detail: None,
        }]),
        error_summary: None,
    }
}

fn build_local_funstat_fallback(
    state: &EngineState,
    peer: PeerId,
    err_detail: Option<&str>,
) -> FunStatSnapshot {
    let dialog_title = state
        .dialogs
        .iter()
        .find(|d| d.peer == peer)
        .map_or_else(|| CompactString::from("Peer"), |d| d.title.clone());
    let (sessions_cnt, events_cnt) = state.accounts.active_account().map_or((0, 0), |acc| {
        (
            state.watcher.online_sessions(acc, peer).len(),
            state.watcher.watch_events(acc, peer).len(),
        )
    });
    FunStatSnapshot {
        peer: Some(peer),
        loading: false,
        reputation_label: CompactString::const_new("Local Telemetry"),
        summary_chips: Arc::from([
            CompactString::from(format!("Sessions: {sessions_cnt}")),
            CompactString::from(format!("Watch Events: {events_cnt}")),
        ]),
        paid_endpoints_json: None,
        history_items: Arc::from([FunStatSummaryItem {
            label: CompactString::const_new("Target"),
            value: dialog_title,
            detail: Some(CompactString::from(format!("ID {}", peer.get()))),
        }]),
        error_summary: err_detail.map(CompactString::from),
    }
}

pub(crate) fn handle_load_media_viewer(state: &mut EngineState, id: FullMsgId) {
    if let Ok(Some(cached)) = state
        .pools
        .tokio_handle()
        .block_on(state.ports.media_cache.get_media(id))
    {
        let mime_type = state
            .timeline
            .get_record(id.peer, state.active_topic, id)
            .and_then(|rec| rec.media)
            .and_then(|m| m.mime_type);
        state.publisher.emit(CoreEvent::MediaViewerReady {
            id,
            bytes: cached,
            mime_type,
        });
        return;
    }

    if let Some(acc) = state.accounts.active_account()
        && let Ok(dl) = state
            .pools
            .tokio_handle()
            .block_on(state.ports.transport.download_media_file(acc, id, None))
    {
        let _ = state.pools.tokio_handle().block_on(
            state
                .ports
                .media_cache
                .put_media(id, Bytes::clone(&dl.bytes)),
        );
        state.publisher.emit(CoreEvent::MediaViewerReady {
            id,
            bytes: dl.bytes,
            mime_type: dl.mime_type,
        });
        return;
    }

    if let Some(rec) = state.timeline.get_record(id.peer, state.active_topic, id)
        && let Some(meta) = rec.media
        && let Some(thumb) = meta.thumbnail_bytes
    {
        state.publisher.emit(CoreEvent::MediaViewerReady {
            id,
            bytes: thumb,
            mime_type: meta.mime_type,
        });
        return;
    }
    state.emit_error(&"media payload unavailable offline");
    state.publisher.emit(CoreEvent::MediaViewerReady {
        id,
        bytes: Bytes::new(),
        mime_type: None,
    });
}

pub(crate) fn handle_select_between(
    state: &mut EngineState,
    peer: PeerId,
    topic: TopicId,
    start_msg: MsgId,
    end_msg: MsgId,
) {
    let disable_limit = if state
        .settings
        .general
        .contains(GeneralToggles::DISABLE_CHAT_SELECTION_LIMIT)
    {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    };
    let selected = state
        .timeline
        .select_between(peer, topic, start_msg, end_msg, disable_limit);
    let count = selected.len();
    state.selected_messages = selected;
    state.emit_toast(CompactString::from(format!("Selected {count} messages")));
}
