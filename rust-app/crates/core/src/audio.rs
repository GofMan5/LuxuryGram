//! Pure-Rust audio playback (`rodio`) engine implementing [`AudioEnginePort`].
//!
//! Drives `rodio` on a dedicated non-blocking device thread (with clean headless fallback when
//! no OS audio device is attached) while delegating decoding and `remember_all_playback_positions`
//! persistence via the internal `audio_decode` helpers.

use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bytes::Bytes;
use luxurygram_domain::{AudioEnginePort, BoxFuture, DomainError, FullMsgId, ToggleState};
use parking_lot::Mutex;
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};

pub use crate::audio_decode::{
    DEFAULT_LONG_TRACK_MIN_SECS, DecodedAudio, DecodedAudioInfo, MAX_REMEMBERED_POSITIONS,
    PlaybackCompletion, PlaybackPositionStore, decode_audio_bytes,
    should_remember_playback_position,
};
use crate::error::CoreError;

/// High-level playback transport state exposed to snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PlaybackState {
    /// No active playback.
    #[default]
    Stopped,
    /// Audio buffer is actively playing.
    Playing,
    /// Playback is paused at `position_secs`.
    Paused,
}

/// Snapshot of [`RodioSymphoniaAudio`] player state and saved position settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioStatusSnapshot {
    /// Currently loaded message audio ID, if any.
    pub current_id: Option<FullMsgId>,
    /// Current playback state.
    pub state: PlaybackState,
    /// Elapsed position in whole seconds.
    pub position_secs: u32,
    /// Total decoded duration in whole seconds.
    pub duration_secs: u32,
    /// Whether playback is running in headless fallback (no OS output device).
    pub headless_fallback: ToggleState,
    /// `LuxuryGram` `remember_all_playback_positions` preference state.
    pub remember_all_positions: ToggleState,
}

impl Default for AudioStatusSnapshot {
    fn default() -> Self {
        Self {
            current_id: None,
            state: PlaybackState::Stopped,
            position_secs: 0,
            duration_secs: 0,
            headless_fallback: ToggleState::Disabled,
            remember_all_positions: ToggleState::Disabled,
        }
    }
}

enum AudioActorCmd {
    Play {
        sample_rate: u32,
        channels: u16,
        samples: Vec<f32>,
        start_secs: u32,
    },
    SetPaused(ToggleState),
    Seek(u32),
    Stop,
    Shutdown,
}

/// Thread-safe `rodio` + `symphonia` playback engine implementing [`AudioEnginePort`].
pub struct RodioSymphoniaAudio {
    tx: flume::Sender<AudioActorCmd>,
    state: Arc<Mutex<SharedAudioState>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

struct SharedAudioState {
    current_id: Option<FullMsgId>,
    playback_state: PlaybackState,
    base_position_secs: u32,
    resumed_at: Option<Instant>,
    duration_secs: u32,
    headless_fallback: ToggleState,
    remember_all_positions: ToggleState,
    last_decoded: Option<DecodedAudioInfo>,
    positions: PlaybackPositionStore,
}

impl Default for SharedAudioState {
    fn default() -> Self {
        Self {
            current_id: None,
            playback_state: PlaybackState::Stopped,
            base_position_secs: 0,
            resumed_at: None,
            duration_secs: 0,
            headless_fallback: ToggleState::Disabled,
            remember_all_positions: ToggleState::Disabled,
            last_decoded: None,
            positions: PlaybackPositionStore::default(),
        }
    }
}

impl core::fmt::Debug for RodioSymphoniaAudio {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RodioSymphoniaAudio")
            .field("status", &self.status())
            .finish()
    }
}

impl RodioSymphoniaAudio {
    /// Spawns the dedicated non-blocking audio device actor thread.
    #[must_use]
    pub fn new(remember_all_positions: ToggleState) -> Self {
        let (tx, rx) = flume::bounded::<AudioActorCmd>(64);
        let state = Arc::new(Mutex::new(SharedAudioState {
            remember_all_positions,
            ..SharedAudioState::default()
        }));
        let worker_state = Arc::clone(&state);
        let worker = std::thread::Builder::new()
            .name("luxury-audio".to_owned())
            .spawn(move || run_audio_actor(&rx, &worker_state))
            .ok();

        Self {
            tx,
            state,
            worker: Mutex::new(worker),
        }
    }

    /// Updates `remember_all_playback_positions` dynamically from [`luxurygram_domain::LuxurySettings`].
    pub fn set_remember_all_positions(&self, enabled: ToggleState) {
        self.state.lock().remember_all_positions = enabled;
    }

    /// Records or resets playback progress for `id` according to `remember_all_positions`.
    pub fn record_progress(
        &self,
        id: FullMsgId,
        position_secs: u32,
        duration_secs: u32,
        completion: PlaybackCompletion,
    ) -> Option<u32> {
        let mut guard = self.state.lock();
        let remember_all = guard.remember_all_positions;
        guard
            .positions
            .record_position(id, position_secs, duration_secs, remember_all, completion)
    }

    /// Returns any previously saved playback position in seconds for `id`.
    #[must_use]
    pub fn saved_position(&self, id: FullMsgId) -> u32 {
        self.state.lock().positions.saved_position(id)
    }

    /// Seeks the currently loaded track to `target_secs`.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Media`] if playback is stopped or [`CoreError::ChannelUnavailable`]
    /// if the audio actor has shut down.
    pub fn seek(&self, target_secs: u32) -> Result<(), CoreError> {
        {
            let mut guard = self.state.lock();
            if guard.playback_state == PlaybackState::Stopped {
                return Err(CoreError::Media {
                    component: "audio",
                    detail: "cannot seek when playback is stopped".to_owned(),
                });
            }
            let clamped = target_secs.min(guard.duration_secs);
            guard.base_position_secs = clamped;
            if guard.playback_state == PlaybackState::Playing {
                guard.resumed_at = Some(Instant::now());
            }
            if let Some(id) = guard.current_id {
                let dur = guard.duration_secs;
                let rem = guard.remember_all_positions;
                guard.positions.record_position(
                    id,
                    clamped,
                    dur,
                    rem,
                    PlaybackCompletion::InProgress,
                );
            }
        }
        self.tx
            .send(AudioActorCmd::Seek(target_secs))
            .map_err(|_| CoreError::ChannelUnavailable {
                channel: "audio",
                reason: "audio actor stopped",
            })
    }

    /// Returns the most recently decoded track metadata, if any.
    #[must_use]
    pub fn last_decoded_info(&self) -> Option<DecodedAudioInfo> {
        self.state.lock().last_decoded.clone()
    }

    /// Returns a snapshot of current playback state and computed position.
    #[must_use]
    pub fn status(&self) -> AudioStatusSnapshot {
        let guard = self.state.lock();
        let elapsed_secs = match (guard.playback_state, guard.resumed_at) {
            (PlaybackState::Playing, Some(since)) => {
                u32::try_from(since.elapsed().as_secs()).unwrap_or(u32::MAX)
            }
            _ => 0,
        };
        let pos = guard
            .base_position_secs
            .saturating_add(elapsed_secs)
            .min(guard.duration_secs.max(guard.base_position_secs));
        AudioStatusSnapshot {
            current_id: guard.current_id,
            state: guard.playback_state,
            position_secs: pos,
            duration_secs: guard.duration_secs,
            headless_fallback: guard.headless_fallback,
            remember_all_positions: guard.remember_all_positions,
        }
    }
}

impl Default for RodioSymphoniaAudio {
    fn default() -> Self {
        Self::new(ToggleState::Disabled)
    }
}

impl Drop for RodioSymphoniaAudio {
    fn drop(&mut self) {
        let _ = self.tx.try_send(AudioActorCmd::Shutdown);
        if let Some(handle) = self.worker.lock().take() {
            let _ = handle.join();
        }
    }
}

impl AudioEnginePort for RodioSymphoniaAudio {
    fn play_audio(
        &self,
        id: FullMsgId,
        data: Bytes,
        start_secs: u32,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            let decoded = decode_audio_bytes(&data).map_err(|_err| DomainError::Unsupported {
                reason: "failed to decode audio payload",
            })?;
            let effective_start = if start_secs > 0 {
                start_secs
            } else {
                let guard = self.state.lock();
                if should_remember_playback_position(
                    decoded.info.duration_secs,
                    guard.remember_all_positions,
                ) {
                    guard.positions.saved_position(id)
                } else {
                    0
                }
            }
            .min(decoded.info.duration_secs);

            {
                let mut guard = self.state.lock();
                if let Some(prev_id) = guard.current_id
                    && prev_id != id
                {
                    let elapsed = guard
                        .resumed_at
                        .map_or(0, |t| u32::try_from(t.elapsed().as_secs()).unwrap_or(0));
                    let prev_pos = guard.base_position_secs.saturating_add(elapsed);
                    let prev_dur = guard.duration_secs;
                    let rem = guard.remember_all_positions;
                    guard.positions.record_position(
                        prev_id,
                        prev_pos,
                        prev_dur,
                        rem,
                        PlaybackCompletion::InProgress,
                    );
                }
                guard.current_id = Some(id);
                guard.playback_state = PlaybackState::Playing;
                guard.base_position_secs = effective_start;
                guard.resumed_at = Some(Instant::now());
                guard.duration_secs = decoded.info.duration_secs;
                guard.last_decoded = Some(decoded.info.clone());
            }

            self.tx
                .send(AudioActorCmd::Play {
                    sample_rate: decoded.info.sample_rate,
                    channels: decoded.info.channels,
                    samples: decoded.samples,
                    start_secs: effective_start,
                })
                .map_err(|_| DomainError::Unsupported {
                    reason: "audio actor unavailable",
                })?;
            Ok(())
        })
    }

    fn set_paused(&self, paused: ToggleState) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            {
                let mut guard = self.state.lock();
                match paused {
                    ToggleState::Enabled if guard.playback_state == PlaybackState::Playing => {
                        let elapsed = guard
                            .resumed_at
                            .map_or(0, |t| u32::try_from(t.elapsed().as_secs()).unwrap_or(0));
                        let pos = guard
                            .base_position_secs
                            .saturating_add(elapsed)
                            .min(guard.duration_secs);
                        guard.base_position_secs = pos;
                        guard.resumed_at = None;
                        guard.playback_state = PlaybackState::Paused;
                        if let Some(id) = guard.current_id {
                            let dur = guard.duration_secs;
                            let rem = guard.remember_all_positions;
                            guard.positions.record_position(
                                id,
                                pos,
                                dur,
                                rem,
                                PlaybackCompletion::InProgress,
                            );
                        }
                    }
                    ToggleState::Disabled if guard.playback_state == PlaybackState::Paused => {
                        guard.playback_state = PlaybackState::Playing;
                        guard.resumed_at = Some(Instant::now());
                    }
                    _ => {}
                }
            }
            self.tx
                .send(AudioActorCmd::SetPaused(paused))
                .map_err(|_| DomainError::Unsupported {
                    reason: "audio actor unavailable",
                })?;
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            {
                let mut guard = self.state.lock();
                if let Some(id) = guard.current_id {
                    let elapsed = guard
                        .resumed_at
                        .map_or(0, |t| u32::try_from(t.elapsed().as_secs()).unwrap_or(0));
                    let pos = guard.base_position_secs.saturating_add(elapsed);
                    let dur = guard.duration_secs;
                    let rem = guard.remember_all_positions;
                    let completion = if dur > 0 && pos >= dur {
                        PlaybackCompletion::Finished
                    } else {
                        PlaybackCompletion::InProgress
                    };
                    guard
                        .positions
                        .record_position(id, pos, dur, rem, completion);
                }
                guard.playback_state = PlaybackState::Stopped;
                guard.resumed_at = None;
                guard.base_position_secs = 0;
            }
            self.tx
                .send(AudioActorCmd::Stop)
                .map_err(|_| DomainError::Unsupported {
                    reason: "audio actor unavailable",
                })?;
            Ok(())
        })
    }
}

fn run_audio_actor(rx: &flume::Receiver<AudioActorCmd>, state: &Arc<Mutex<SharedAudioState>>) {
    let mut sink_holder: Option<MixerDeviceSink> = None;
    let mut player: Option<Player> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioActorCmd::Play {
                sample_rate,
                channels,
                samples,
                start_secs,
            } => {
                if let Some(prev) = player.take() {
                    prev.stop();
                }
                if sink_holder.is_none() {
                    match DeviceSinkBuilder::open_default_sink() {
                        Ok(mut sink) => {
                            sink.log_on_drop(false);
                            sink_holder = Some(sink);
                        }
                        Err(_) => {
                            state.lock().headless_fallback = ToggleState::Enabled;
                        }
                    }
                }
                if let (Some(sink), Some(ch), Some(sr)) = (
                    sink_holder.as_ref(),
                    NonZeroU16::new(channels),
                    NonZeroU32::new(sample_rate),
                ) {
                    let next_player = Player::connect_new(sink.mixer());
                    next_player.append(SamplesBuffer::new(ch, sr, samples));
                    if start_secs > 0 {
                        let _ = next_player.try_seek(Duration::from_secs(u64::from(start_secs)));
                    }
                    next_player.play();
                    player = Some(next_player);
                }
            }
            AudioActorCmd::SetPaused(paused) => {
                if let Some(active) = player.as_ref() {
                    match paused {
                        ToggleState::Enabled => active.pause(),
                        ToggleState::Disabled => active.play(),
                    }
                }
            }
            AudioActorCmd::Seek(secs) => {
                if let Some(active) = player.as_ref() {
                    let _ = active.try_seek(Duration::from_secs(u64::from(secs)));
                }
            }
            AudioActorCmd::Stop => {
                if let Some(active) = player.take() {
                    active.stop();
                }
            }
            AudioActorCmd::Shutdown => {
                if let Some(active) = player.take() {
                    active.stop();
                }
                break;
            }
        }
    }
}
