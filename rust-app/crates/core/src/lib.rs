//! Multithreaded `LuxuryGram` application engine, Ghost Mode, Anti-Recall, Watcher,
//! Regex/Zalgo filtering, `MessageShot` PNG export, translation, `FunStat`, loopback `WebApp`
//! proxy, audio playback, adaptive cover-art palette extraction, and `ArcSwap<UiSnapshot>` bus.

#![forbid(unsafe_code)]

pub mod accounts;
pub mod audio;
mod audio_decode;
pub mod engine;
mod engine_dispatch;
mod engine_downloads;
mod engine_features;
mod engine_folders;
mod engine_media_ops;
mod engine_ops;
mod engine_prefetch;
mod engine_preview;
mod engine_seed;
mod engine_seed_media;
mod engine_updates;
pub mod error;
pub mod filters;
mod filters_backup;
mod filters_zalgo;
pub mod forwarding;
pub mod funstat;
pub mod ghost;
mod ghost_worker;
mod message_details;
pub mod message_shot;
mod message_shot_raster;
pub mod palette;
mod palette_quant;
mod passcode;
mod preview_transport;
pub mod runtime;
mod storage_actor;
pub mod timeline;
mod timeline_reply;
pub mod translator;
pub mod watcher;
mod watcher_presence;
pub mod webapp_proxy;
mod webapp_proxy_dns;
mod webapp_proxy_tunnel;

pub use crate::accounts::{
    CounterVisibility, LocalPasscodeManager, MAX_QUEUED_POWEROFF_ACTIONS, MultiAccountManager,
    PasscodeStrengthFeedback, PausedRecordingDraft, QueuedAccountAction, UnlockOutcome,
    WRONG_PASSCODE_COOLDOWN_NS, evaluate_passcode_strength,
};
pub use crate::audio::{
    AudioStatusSnapshot, DEFAULT_LONG_TRACK_MIN_SECS, DecodedAudio, DecodedAudioInfo,
    MAX_REMEMBERED_POSITIONS, PlaybackCompletion, PlaybackPositionStore, PlaybackState,
    RodioSymphoniaAudio, decode_audio_bytes, should_remember_playback_position,
};
pub use crate::engine::{CoreEngine, CorePorts, EngineStartMode};
pub use crate::error::CoreError;
pub use crate::filters::{
    FILTER_BACKUP_VERSION, FilterEngine, FilterImportOutcome, FilterMessageInput, FilterVerdict,
    ImportRejections, MAX_CACHED_FILTER_VERDICTS, MAX_FILTER_BACKUP_BYTES,
    MAX_FILTER_BACKUP_ENTRIES, MAX_PATTERN_CHARS, MAX_SHADOW_BAN_IDS, REGEX_EVALUATION_BUDGET,
    ShadowBanSet, TelegramBlockedStatus, export_filters_json_v2, filter_zalgo, format_filter_uuid,
    import_filters_json_v2, parse_filter_uuid, publish_to_dpaste,
};
pub use crate::forwarding::{
    ForwardBackend, ForwardChunk, ForwardChunkMode, ForwardItemSnapshot, ForwardPlanner,
    ForwardProgressSnapshot, ForwardSession, ForwardStage, ForwardTarget, SourceForwardRestriction,
    execute_forward_chunks,
};
pub use crate::funstat::{
    CacheMode, FUNSTAT_FREE_CACHE_TTL_MS, FUNSTAT_PAID_CACHE_TTL_MS, FunStatCacheEntry,
    FunStatClient, FunStatEndpoint, FunStatResponse, MAX_FUNSTAT_CACHE_ENTRIES,
    MAX_FUNSTAT_ENTRY_BYTES, jwt_fingerprint, normalize_base_url,
};
pub use crate::ghost::{
    ChatSilenceMandate, GHOST_BASE_SCHEDULE_DELAY_SECS, GhostEngine, GhostScheduleInput,
    GhostScheduleKind, GhostScopeMode, LUXURY_WORKER_INTERVAL, LuxuryWorker, OfflineStatusSender,
    ProxyPresence,
};
pub use crate::message_shot::{
    AnonymousMapper, MAX_MESSAGE_SHOT_PIXELS, MessageShotConfig, MessageShotFlags, MessageShotItem,
    MessageShotOutput, render_message_shot_png, render_message_shot_rgba,
};
pub use crate::palette::{
    AdaptivePalette, AdaptivePaletteQuantizer, DEFAULT_MAX_PALETTE_COLORS, DEFAULT_RESIZE_AREA,
    PaletteSwatch,
};
pub use crate::preview_transport::{
    PREVIEW_ALT_ACCOUNT_ID, PREVIEW_PRIMARY_ACCOUNT_ID, PreviewLocalTransport,
};
pub use crate::runtime::{
    COMMAND_BUS_CAPACITY, ComputeBudget, CoreRecord, EVENT_BUS_CAPACITY, EngineHandles,
    RuntimePools, STORAGE_QUEUE_CAPACITY, SnapshotPublisher, StoragePorts, StorageWriteOp,
    StorageWriterActor, Topology, create_engine_buses,
};
pub use crate::timeline::{
    FilterDisplayMode, MAX_DETAILS_FILENAME_CHARS, MAX_PSEUDO_REPLY_CHARS, MediaDetailsInput,
    MessageDetailsField, MessageDetailsInput, MessageDetailsReport, PseudoReplyRequest,
    PseudoReplyResult, ReplyChatContext, ReplyTargetState, SenderTable, TimelineManager,
    TimelineSnapshotQuery, TimestampPrecision, format_calendar_date, format_clock_time,
    format_datetime_with_seconds, format_message_details, pseudo_reply_prefix,
    user_id_from_pack_id,
};
pub use crate::translator::{
    MAX_TRANSLATION_CACHE, MAX_TRANSLATION_RESPONSE_BYTES, MultiTranslator,
    NativeTranslateDelegate, TelegramTranslateDelegate, TranslatorEndpoints,
};
pub use crate::watcher::{
    AntiRecallAndWatcher, BotPeerKind, MAX_WATCHED_DIALOGS, MAX_WATCHED_FILE_BYTES,
    MAX_WATCHED_TOTAL_BYTES, MAX_WATCHER_RECORDS_PER_PEER, PasscodeLockState, PresenceTracker,
    PresenceTransition, RetainedDeletedEntry, SLEEP_GAP_THRESHOLD_SECS, SavabilityContext,
    ServerUserStatus, TrackingPermission, WatchedDialogState, format_watched_media_filename,
    is_message_savable, is_shared_media_visible,
};
pub use crate::webapp_proxy::{
    CLIENT_HELLO_SPLIT_DELAY_MS, CLIENT_HELLO_SPLIT_OFFSET, CONNECT_TIMEOUT_MS, ConnectTarget,
    DEFAULT_DOH_ENDPOINT, DOH_TIMEOUT_MS, DnsCache, HttpForwardRequest, IDLE_TIMEOUT_MS,
    MAX_DNS_CACHE_ENTRIES, MAX_DNS_TTL_SECS, MAX_HTTP_HEADER_BYTES, MAX_WEBAPP_PROXY_SESSIONS,
    MIN_DNS_TTL_SECS, UpstreamProxyMode, WebAppLoopbackProxy, WebAppProxyConfig, WebAppRoute,
    builtin_fallback_ip, choose_webapp_route, is_loopback_host, is_self_tunnel,
    parse_http_connect_target, parse_http_forward_request, should_split_tls_client_hello,
};
