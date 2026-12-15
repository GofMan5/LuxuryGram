//! Pure-Rust `symphonia` audio decoder and `remember_all_playback_positions` store.

use std::collections::{HashMap, VecDeque};
use std::io::Cursor;

use bytes::Bytes;
use luxurygram_domain::{FullMsgId, ToggleState};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::{MetadataOptions, StandardTag};

use crate::error::CoreError;

/// Default Telegram Desktop duration threshold (`20m`) when `remember_all_playback_positions`
/// is disabled.
pub const DEFAULT_LONG_TRACK_MIN_SECS: u32 = 1200;

/// Maximum track positions retained in memory before FIFO eviction.
pub const MAX_REMEMBERED_POSITIONS: usize = 2048;

/// Playback completion state passed when updating remembered track progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant playback completion flag"
)]
pub enum PlaybackCompletion {
    /// Track is still playing or paused before the end.
    InProgress,
    /// Track reached the end and its saved position must reset to `0`.
    Finished,
}

/// Returns `true` when playback progress should be persisted for a track of `duration_secs`.
#[must_use]
pub const fn should_remember_playback_position(
    duration_secs: u32,
    remember_all: ToggleState,
) -> bool {
    match remember_all {
        ToggleState::Enabled => duration_secs > 0,
        ToggleState::Disabled => duration_secs >= DEFAULT_LONG_TRACK_MIN_SECS,
    }
}

/// Bounded FIFO store of remembered playback positions (`FullMsgId -> seconds`).
#[derive(Debug, Clone, Default)]
pub struct PlaybackPositionStore {
    positions: HashMap<FullMsgId, u32>,
    order: VecDeque<FullMsgId>,
}

impl PlaybackPositionStore {
    /// Records or clears playback position according to `remember_all` and `completion`.
    pub fn record_position(
        &mut self,
        id: FullMsgId,
        position_secs: u32,
        duration_secs: u32,
        remember_all: ToggleState,
        completion: PlaybackCompletion,
    ) -> Option<u32> {
        if completion == PlaybackCompletion::Finished || position_secs == 0 {
            self.positions.remove(&id);
            return None;
        }
        if !should_remember_playback_position(duration_secs, remember_all) {
            return None;
        }
        let clamped = position_secs.min(duration_secs.saturating_sub(1).max(1));
        if !self.positions.contains_key(&id) {
            while self.positions.len() >= MAX_REMEMBERED_POSITIONS {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.positions.remove(&oldest);
            }
            self.order.push_back(id);
        }
        self.positions.insert(id, clamped);
        Some(clamped)
    }

    /// Returns the remembered playback position in seconds, or `0` if none is saved.
    #[must_use]
    pub fn saved_position(&self, id: FullMsgId) -> u32 {
        self.positions.get(&id).copied().unwrap_or(0)
    }

    /// Removes any saved position for `id`.
    pub fn clear_position(&mut self, id: FullMsgId) {
        self.positions.remove(&id);
    }

    /// Returns the number of remembered entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.positions.len()
    }

    /// Returns `true` when no positions are currently stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }
}

/// Decoded audio stream parameters, metadata tags, and optional embedded artwork.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedAudioInfo {
    /// Output sample rate in Hz.
    pub sample_rate: u32,
    /// Interleaved channel count.
    pub channels: u16,
    /// Whole-second decoded duration.
    pub duration_secs: u32,
    /// Track title tag when embedded in container metadata.
    pub title: Option<String>,
    /// Artist tag when embedded in container metadata.
    pub artist: Option<String>,
    /// Album tag when embedded in container metadata.
    pub album: Option<String>,
    /// Embedded front/cover artwork bytes when present.
    pub cover_art: Option<Bytes>,
}

/// Fully decoded interleaved `f32` audio buffer ready for `rodio` playback.
#[derive(Debug, Clone)]
pub struct DecodedAudio {
    /// Stream metadata and sample parameters.
    pub info: DecodedAudioInfo,
    /// Interleaved `f32` PCM samples (`[-1.0, 1.0]`).
    pub samples: Vec<f32>,
}

/// Decodes arbitrary encoded audio container bytes (WAV/OGG/MP3/AAC/FLAC/MP4) using `symphonia`.
///
/// # Errors
///
/// Returns [`CoreError::Media`] if the buffer is empty, probing fails, no audio track is present,
/// or zero PCM frames are decoded.
pub fn decode_audio_bytes(bytes: &[u8]) -> Result<DecodedAudio, CoreError> {
    if bytes.is_empty() {
        return Err(CoreError::Media {
            component: "audio",
            detail: "cannot decode empty audio payload".to_owned(),
        });
    }

    let cursor = Box::new(Cursor::new(bytes.to_vec()));
    let mss = MediaSourceStream::new(cursor, MediaSourceStreamOptions::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|err| CoreError::Media {
            component: "audio",
            detail: format!("audio container probe failed: {err}"),
        })?;

    let (title, artist, album, cover_art) = extract_container_metadata(format.as_mut());
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| CoreError::Media {
            component: "audio",
            detail: "no audio track found in container".to_owned(),
        })?;
    let track_id = track.id;
    let audio_params = match &track.codec_params {
        Some(CodecParameters::Audio(params)) => params.clone(),
        _ => {
            return Err(CoreError::Media {
                component: "audio",
                detail: "selected track has no audio codec parameters".to_owned(),
            });
        }
    };

    let mut decoder = match symphonia::default::get_codecs()
        .make_audio_decoder(&audio_params, &AudioDecoderOptions::default())
    {
        Ok(dec) => dec,
        Err(err) => {
            if let Some(wav) = try_decode_pcm_wav(bytes, title, artist, album, cover_art) {
                return Ok(wav);
            }
            return Err(CoreError::Media {
                component: "audio",
                detail: format!("failed to initialize audio decoder: {err}"),
            });
        }
    };

    let (mut sample_rate, mut channels_usize) = (audio_params.sample_rate.unwrap_or(0), 0_usize);
    let (mut samples, mut scratch) = (Vec::new(), Vec::new());

    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != track_id {
            continue;
        }
        if let Ok(decoded) = decoder.decode(&packet) {
            if sample_rate == 0 {
                sample_rate = decoded.spec().rate();
            }
            if channels_usize == 0 {
                channels_usize = decoded.num_planes();
            }
            scratch.clear();
            decoded.copy_to_vec_interleaved::<f32>(&mut scratch);
            samples.extend_from_slice(&scratch);
        }
    }

    if sample_rate == 0 || channels_usize == 0 || samples.is_empty() {
        return Err(CoreError::Media {
            component: "audio",
            detail: "decoded audio stream produced zero PCM frames".to_owned(),
        });
    }

    let channels = u16::try_from(channels_usize).map_err(|_| CoreError::Media {
        component: "audio",
        detail: "channel count exceeds u16".to_owned(),
    })?;
    let frames = samples.len() / channels_usize;
    let duration_secs =
        u32::try_from(frames / usize::try_from(sample_rate).unwrap_or(1)).unwrap_or(u32::MAX);

    Ok(DecodedAudio {
        info: DecodedAudioInfo {
            sample_rate,
            channels,
            duration_secs,
            title,
            artist,
            album,
            cover_art,
        },
        samples,
    })
}

fn extract_container_metadata(
    format: &mut dyn FormatReader,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Bytes>,
) {
    let (mut title, mut artist, mut album, mut cover_art) = (None, None, None, None);
    if let Some(rev) = format.metadata().current() {
        for tag in &rev.media.tags {
            match &tag.std {
                Some(StandardTag::TrackTitle(val)) if title.is_none() => {
                    title = Some(val.as_str().to_owned());
                }
                Some(StandardTag::Artist(val)) if artist.is_none() => {
                    artist = Some(val.as_str().to_owned());
                }
                Some(StandardTag::Album(val)) if album.is_none() => {
                    album = Some(val.as_str().to_owned());
                }
                _ => {}
            }
        }
        if let Some(visual) = rev.media.visuals.first() {
            cover_art = Some(Bytes::copy_from_slice(&visual.data));
        }
    }
    (title, artist, album, cover_art)
}

fn try_decode_pcm_wav(
    bytes: &[u8],
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    cover_art: Option<Bytes>,
) -> Option<DecodedAudio> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12_usize;
    let mut format_tag = 0_u16;
    let mut channels = 0_u16;
    let mut sample_rate = 0_u32;
    let mut bits_per_sample = 0_u16;
    let mut data_slice: Option<&[u8]> = None;

    while offset.saturating_add(8) <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size = usize::try_from(u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]))
        .ok()?;
        let body_start = offset + 8;
        let body_end = body_start.checked_add(chunk_size)?.min(bytes.len());
        let body = &bytes[body_start..body_end];

        if chunk_id == b"fmt " && body.len() >= 16 {
            format_tag = u16::from_le_bytes([body[0], body[1]]);
            channels = u16::from_le_bytes([body[2], body[3]]);
            sample_rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            bits_per_sample = u16::from_le_bytes([body[14], body[15]]);
        } else if chunk_id == b"data" {
            data_slice = Some(body);
        }
        let padded = chunk_size.saturating_add(chunk_size & 1);
        offset = body_start.checked_add(padded)?;
    }

    let data = data_slice?;
    if channels == 0 || sample_rate == 0 {
        return None;
    }
    let samples: Vec<f32> = match (format_tag, bits_per_sample) {
        (1, 8) => data
            .iter()
            .map(|&b| (f32::from(b) - 128.0_f32) / 128.0_f32)
            .collect(),
        (1, 16) => data
            .chunks_exact(2)
            .map(|c| f32::from(i16::from_le_bytes([c[0], c[1]])) / 32_768.0_f32)
            .collect(),
        (3, 32) => data
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
        _ => return None,
    };
    if samples.is_empty() {
        return None;
    }
    let ch_usize = usize::from(channels);
    let frames = samples.len() / ch_usize;
    let duration_secs =
        u32::try_from(frames / usize::try_from(sample_rate).ok()?).unwrap_or(u32::MAX);
    Some(DecodedAudio {
        info: DecodedAudioInfo {
            sample_rate,
            channels,
            duration_secs,
            title,
            artist,
            album,
            cover_art,
        },
        samples,
    })
}
