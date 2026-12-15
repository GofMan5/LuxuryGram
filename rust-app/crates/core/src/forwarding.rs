//! Intelligent & custom forwarding chunk planner and progress-tracked pipeline.

use core::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_domain::{
    AccountId, BoxFuture, DomainError, EntitySpan, ForwardAttribution, FullMsgId, MsgFlags, PeerId,
    TopicId,
};
use luxurygram_l10n::{Locale, format_forward_progress, format_forward_skipped_count};
use parking_lot::Mutex;
use smallvec::SmallVec;

use crate::error::CoreError;

/// Indicates whether the source chat restricts forwarding (`chat.noforwards`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant source chat forward restriction"
)]
pub enum SourceForwardRestriction {
    /// Source permits native Telegram forwarding.
    Allowed,
    /// Source restricts native forwarding (`noForwards`).
    Restricted,
}

/// Immutable snapshot of one message queued for forwarding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardItemSnapshot {
    /// Original message key.
    pub id: FullMsgId,
    /// Album group identifier when part of a media group.
    pub group_id: Option<u64>,
    /// Extracted body/caption text.
    pub text: CompactString,
    /// Formatting entities.
    pub entities: SmallVec<[EntitySpan; 4]>,
    /// Message flags (`DELETED`, `VIEW_ONCE`, `HAS_MEDIA`).
    pub flags: MsgFlags,
    /// Source chat `noForwards` flag.
    pub restriction: SourceForwardRestriction,
    /// Optional already-cached media payload bytes.
    pub media_bytes: Option<Bytes>,
    /// Expected media byte size (`0` for text-only).
    pub expected_media_bytes: u64,
}

/// Chunk dispatch strategy chosen by [`ForwardPlanner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant forwarding execution strategy"
)]
pub enum ForwardChunkMode {
    /// Eligible for native server-side `messages.forwardMessages`.
    NativeBatch,
    /// Requires local download + re-upload/re-send (`noForwards`, deleted, TTL, or stripped attribution).
    LuxuryReupload,
}

/// Contiguous slice of messages sharing a [`ForwardChunkMode`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardChunk {
    /// Execution mode for this chunk.
    pub mode: ForwardChunkMode,
    /// Ordered messages belonging to this chunk.
    pub items: Vec<ForwardItemSnapshot>,
}

/// Progress phase of an active forward job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ForwardStage {
    /// Inspecting items and building chunks.
    Preparing,
    /// Fetching protected or cached media payloads.
    Downloading,
    /// Sending native batches or re-uploading items.
    Sending,
    /// Job completed or cancelled.
    Finished,
}

/// Live progress snapshot surfaced to the chat bottom bar / toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForwardProgressSnapshot {
    /// Total planned chunks.
    pub total_chunks: usize,
    /// Completed chunks so far.
    pub current_chunk: usize,
    /// Total messages in active chunk or job.
    pub total_messages: usize,
    /// Successfully sent messages.
    pub sent_messages: usize,
    /// Messages skipped because protected media could not be fetched.
    pub skipped_messages: usize,
    /// Current pipeline stage.
    pub stage: ForwardStage,
    /// Whether cancellation was requested.
    pub stop_requested: bool,
}

/// Thread-safe progress & cancellation handle for a running forward job.
#[derive(Debug)]
pub struct ForwardSession {
    stop: AtomicBool,
    snapshot: Mutex<ForwardProgressSnapshot>,
}

impl ForwardSession {
    /// Creates a new forward progress session for `total_chunks` and `total_messages`.
    pub fn new(total_chunks: usize, total_messages: usize) -> Self {
        Self {
            stop: AtomicBool::new(false),
            snapshot: Mutex::new(ForwardProgressSnapshot {
                total_chunks,
                current_chunk: 0,
                total_messages,
                sent_messages: 0,
                skipped_messages: 0,
                stage: ForwardStage::Preparing,
                stop_requested: false,
            }),
        }
    }

    /// Requests cooperative cancellation between items/chunks.
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.snapshot.lock().stop_requested = true;
    }

    /// Returns whether cancellation was requested.
    pub fn is_stop_requested(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// Reads the current progress snapshot.
    pub fn snapshot(&self) -> ForwardProgressSnapshot {
        *self.snapshot.lock()
    }

    /// Formats localized progress (`sent X of Y`, `skipped Z`).
    pub fn format_status(&self, locale: Locale) -> CompactString {
        let snap = self.snapshot();
        let mut out = format_forward_progress(
            locale,
            u64::try_from(snap.sent_messages).unwrap_or(u64::MAX),
            u64::try_from(snap.total_messages).unwrap_or(u64::MAX),
        );
        if snap.skipped_messages > 0 {
            out.push_str(", ");
            out.push_str(&format_forward_skipped_count(
                locale,
                u64::try_from(snap.skipped_messages).unwrap_or(u64::MAX),
            ));
        }
        out
    }

    fn set_stage(&self, stage: ForwardStage) {
        self.snapshot.lock().stage = stage;
    }

    fn add_sent(&self, count: usize) {
        let mut guard = self.snapshot.lock();
        guard.sent_messages = guard.sent_messages.saturating_add(count);
    }

    fn add_skipped(&self, count: usize) {
        let mut guard = self.snapshot.lock();
        guard.skipped_messages = guard.skipped_messages.saturating_add(count);
    }

    fn advance_chunk(&self) {
        let mut guard = self.snapshot.lock();
        guard.current_chunk = guard.current_chunk.saturating_add(1);
    }
}

/// Pure chunk planner classifying native vs luxury-reupload forwarding segments.
#[derive(Debug, Clone, Copy, Default)]
pub struct ForwardPlanner;

impl ForwardPlanner {
    /// Returns `true` when `item` requires `LuxuryGram` snapshot/re-upload instead of native forward.
    pub const fn needs_luxury_forward(
        item: &ForwardItemSnapshot,
        attribution: ForwardAttribution,
    ) -> bool {
        !matches!(attribution, ForwardAttribution::PreserveAuthor)
            || matches!(item.restriction, SourceForwardRestriction::Restricted)
            || item.flags.contains(MsgFlags::DELETED)
            || item.flags.contains(MsgFlags::VIEW_ONCE)
    }

    /// Groups consecutive items with the same [`ForwardChunkMode`] into ordered chunks.
    pub fn plan_intelligent_chunks(
        items: Vec<ForwardItemSnapshot>,
        attribution: ForwardAttribution,
    ) -> Vec<ForwardChunk> {
        let mut chunks: Vec<ForwardChunk> = Vec::new();
        for item in items {
            let mode = if Self::needs_luxury_forward(&item, attribution) {
                ForwardChunkMode::LuxuryReupload
            } else {
                ForwardChunkMode::NativeBatch
            };
            if let Some(last) = chunks.last_mut()
                && last.mode == mode
            {
                last.items.push(item);
            } else {
                chunks.push(ForwardChunk {
                    mode,
                    items: vec![item],
                });
            }
        }
        chunks
    }

    /// Forces all `items` into one [`ForwardChunkMode::LuxuryReupload`] chunk (`forwardMessages`).
    pub fn plan_full_luxury(items: Vec<ForwardItemSnapshot>) -> Vec<ForwardChunk> {
        if items.is_empty() {
            return Vec::new();
        }
        vec![ForwardChunk {
            mode: ForwardChunkMode::LuxuryReupload,
            items,
        }]
    }
}

/// Execution destination metadata for a forwarding pipeline run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForwardTarget {
    /// Active sending account.
    pub account: AccountId,
    /// Destination peer.
    pub to_peer: PeerId,
    /// Destination forum topic.
    pub to_topic: TopicId,
    /// Attribution & caption stripping option.
    pub attribution: ForwardAttribution,
}

/// Transport-agnostic execution backend for native batches and luxury re-uploads.
pub trait ForwardBackend: Send + Sync {
    /// Executes a server-side native forward batch.
    fn forward_native_batch<'a>(
        &'a self,
        target: ForwardTarget,
        ids: &'a [FullMsgId],
    ) -> BoxFuture<'a, Result<(), DomainError>>;

    /// Fetches missing protected media bytes when `item.media_bytes` is `None`.
    fn fetch_protected_media(
        &self,
        account: AccountId,
        id: FullMsgId,
    ) -> BoxFuture<'_, Result<Bytes, DomainError>>;

    /// Re-sends or re-uploads a single luxury-forwarded item.
    fn send_luxury_item<'a>(
        &'a self,
        target: ForwardTarget,
        text: &'a str,
        entities: &'a [EntitySpan],
        media: Option<Bytes>,
    ) -> BoxFuture<'a, Result<(), DomainError>>;
}

/// Runs planned [`ForwardChunk`]s through `backend`, updating `session` progress cleanly.
///
/// # Errors
///
/// Returns [`CoreError::Domain`] if a native batch fails, if cancelled, or if every item was skipped.
pub async fn execute_forward_chunks(
    chunks: &[ForwardChunk],
    target: ForwardTarget,
    session: &Arc<ForwardSession>,
    backend: &dyn ForwardBackend,
) -> Result<ForwardProgressSnapshot, CoreError> {
    let mut total_attempted = 0_usize;
    for chunk in chunks {
        if session.is_stop_requested() {
            session.set_stage(ForwardStage::Finished);
            return Err(CoreError::Domain(DomainError::Unsupported {
                reason: "forward cancelled by user",
            }));
        }

        match chunk.mode {
            ForwardChunkMode::NativeBatch => {
                session.set_stage(ForwardStage::Sending);
                let ids: Vec<FullMsgId> = chunk.items.iter().map(|i| i.id).collect();
                total_attempted = total_attempted.saturating_add(ids.len());
                backend.forward_native_batch(target, &ids).await?;
                session.add_sent(ids.len());
            }
            ForwardChunkMode::LuxuryReupload => {
                for item in &chunk.items {
                    if session.is_stop_requested() {
                        session.set_stage(ForwardStage::Finished);
                        return Err(CoreError::Domain(DomainError::Unsupported {
                            reason: "forward cancelled by user",
                        }));
                    }
                    total_attempted = total_attempted.saturating_add(1);
                    let media = resolve_item_media(target.account, item, session, backend).await;
                    let strip_caption = matches!(
                        target.attribution,
                        ForwardAttribution::HideCaptions
                            | ForwardAttribution::HideAuthorAndCaptions
                    ) && item.flags.contains(MsgFlags::HAS_MEDIA);
                    let text = if strip_caption {
                        ""
                    } else {
                        item.text.as_str()
                    };
                    let entities: &[EntitySpan] = if strip_caption { &[] } else { &item.entities };

                    if text.is_empty() && media.is_none() {
                        session.add_skipped(1);
                        continue;
                    }
                    session.set_stage(ForwardStage::Sending);
                    if backend
                        .send_luxury_item(target, text, entities, media)
                        .await
                        .is_ok()
                    {
                        session.add_sent(1);
                    } else {
                        session.add_skipped(1);
                    }
                }
            }
        }
        session.advance_chunk();
    }

    session.set_stage(ForwardStage::Finished);
    let snap = session.snapshot();
    if total_attempted > 0 && snap.sent_messages == 0 {
        return Err(CoreError::Domain(DomainError::Unsupported {
            reason: "all forwarded items were skipped or failed",
        }));
    }
    Ok(snap)
}

async fn resolve_item_media(
    account: AccountId,
    item: &ForwardItemSnapshot,
    session: &ForwardSession,
    backend: &dyn ForwardBackend,
) -> Option<Bytes> {
    if !item.flags.contains(MsgFlags::HAS_MEDIA) {
        return None;
    }
    if let Some(bytes) = &item.media_bytes {
        let actual = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if actual >= item.expected_media_bytes {
            return Some(bytes.clone());
        }
    }
    session.set_stage(ForwardStage::Downloading);
    match backend.fetch_protected_media(account, item.id).await {
        Ok(fetched) => {
            let actual = u64::try_from(fetched.len()).unwrap_or(u64::MAX);
            (actual >= item.expected_media_bytes).then_some(fetched)
        }
        Err(_) => None,
    }
}

/// Helper formatting diagnostic summary without exposing raw internals.
#[derive(Debug)]
pub struct ForwardDiagnostic {
    /// Summary string.
    pub summary: String,
}

impl fmt::Display for ForwardDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.summary)
    }
}
