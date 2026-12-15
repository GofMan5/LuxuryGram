//! Ghost Mode policy engine, `+12s` scheduling math, story restore, and `LuxuryWorker`.

use foldhash::{HashMap, HashMapExt};
use luxurygram_domain::{
    AccountId, DomainError, GhostConfig, GhostFlags, GhostProfile, GhostReadBehavior,
    GhostSendWithoutSound, GhostStoryRestoreSnapshot, MAX_GHOST_ACCOUNT_PROFILES,
    SendSoundOverride, ToggleState,
};

use crate::error::CoreError;
pub use crate::ghost_worker::{LUXURY_WORKER_INTERVAL, LuxuryWorker, OfflineStatusSender};

/// Base Ghost scheduling delay in seconds (`+12s`).
pub const GHOST_BASE_SCHEDULE_DELAY_SECS: i64 = 12;

const FLAG_PAIRS: [(GhostFlags, GhostFlags); 5] = [
    (
        GhostFlags::SUPPRESS_READ_MESSAGES,
        GhostFlags::LOCK_READ_MESSAGES,
    ),
    (
        GhostFlags::SUPPRESS_READ_STORIES,
        GhostFlags::LOCK_READ_STORIES,
    ),
    (
        GhostFlags::SUPPRESS_ONLINE_PACKETS,
        GhostFlags::LOCK_ONLINE_PACKETS,
    ),
    (
        GhostFlags::SUPPRESS_UPLOAD_PROGRESS,
        GhostFlags::LOCK_UPLOAD_PROGRESS,
    ),
    (
        GhostFlags::SEND_OFFLINE_AFTER_ONLINE,
        GhostFlags::LOCK_OFFLINE_AFTER_ONLINE,
    ),
];

/// Message category checked against Ghost Mode's `UseScheduledMessages` exclusions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum GhostScheduleKind {
    /// Ordinary message or media attachment eligible for Ghost scheduling.
    Regular,
    /// Business quick reply (`shortcutId` stored rather than immediately sent).
    QuickReply,
    /// Business welcome template (`welcomeTemplate` stored locally/server-side).
    WelcomeTemplate,
    /// View-once / self-destructing timer media (`ttlSeconds > 0`).
    TtlViewOnce,
    /// TON stake animated dice (`tonDice` cannot be scheduled).
    TonDice,
    /// Ephemeral bot inline/command/contact/location action.
    EphemeralBotCommand,
}

/// Network proxy status impacting Ghost scheduling delay (`ceil(delay * 1.2)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant proxy status for Ghost scheduling delay"
)]
pub enum ProxyPresence {
    /// Direct connection.
    Direct,
    /// Explicit proxy active (`+20%` rounded up).
    Proxied,
}

/// Chat-level silence constraint (channels with silent broadcast or Telegram support chats).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant chat silence mandate"
)]
pub enum ChatSilenceMandate {
    /// User/Ghost choice controls notification sound.
    Normal,
    /// Chat policy forces silent delivery; `SendWithSound` must not be offered.
    MandatesSilence,
}

/// Input parameters for [`GhostEngine::apply_ghost_scheduling`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhostScheduleInput {
    /// Message category for exclusion checking.
    pub kind: GhostScheduleKind,
    /// Existing explicit `schedule_date` if the user manually scheduled the message.
    pub existing_schedule_date: Option<i64>,
    /// Total attached file size in bytes (`0` for text-only).
    pub total_file_bytes: u64,
    /// Whether an explicit proxy is currently active.
    pub proxy: ProxyPresence,
}

#[derive(Debug, Clone)]
struct StoryGhostSession {
    snapshot: GhostStoryRestoreSnapshot,
    applied_flags: GhostFlags,
    revisions: [u64; 5],
}

/// Ghost Mode coordinator managing global + 64 per-account profiles, Shift-locks, and stories.
#[derive(Debug, Clone, Default)]
pub struct GhostEngine {
    config: GhostConfig,
    use_global_profile: bool,
    revisions: HashMap<Option<AccountId>, [u64; 5]>,
    story_session: Option<StoryGhostSession>,
}

impl GhostEngine {
    /// Builds a [`GhostEngine`] from persisted [`GhostConfig`].
    pub fn new(config: GhostConfig) -> Self {
        Self {
            config,
            use_global_profile: true,
            revisions: HashMap::new(),
            story_session: None,
        }
    }

    /// Enables or disables sharing the global profile across accounts (`useGlobalGhostMode`).
    pub fn set_use_global_profile(&mut self, scope: GhostScopeMode) {
        self.use_global_profile = matches!(scope, GhostScopeMode::Global);
    }

    /// Applies CLI `-ghost` override immediately regardless of persisted profile count.
    pub fn force_cli_ghost(&mut self, state: ToggleState) {
        self.config.cli_forced = state.is_enabled();
    }

    /// Returns the underlying [`GhostConfig`].
    pub const fn config(&self) -> &GhostConfig {
        &self.config
    }

    /// Replaces the underlying [`GhostConfig`] while preserving active CLI forcing if enabled.
    pub fn replace_config(&mut self, mut config: GhostConfig) {
        if self.config.cli_forced {
            config.cli_forced = true;
        }
        self.config = config;
    }

    /// Resolves the effective [`GhostProfile`] for `account` (or global fallback if `None`).
    pub fn effective_profile(&self, account: Option<AccountId>) -> GhostProfile {
        let mut profile = match account {
            Some(acc) if !self.use_global_profile => self.config.effective_for(acc),
            Some(_) | None => {
                let mut p = self.config.global;
                if self.config.cli_forced {
                    p.flags.insert(GhostFlags::PACKET_MASK);
                }
                p
            }
        };
        if self.config.cli_forced {
            profile.flags.insert(GhostFlags::PACKET_MASK);
        }
        profile
    }

    /// Returns `true` when all 5 Ghost packet switches are either active or Shift-locked.
    pub const fn is_ghost_active(flags: GhostFlags) -> bool {
        let f = flags;
        (f.contains(GhostFlags::SUPPRESS_READ_MESSAGES)
            || f.contains(GhostFlags::LOCK_READ_MESSAGES))
            && (f.contains(GhostFlags::SUPPRESS_READ_STORIES)
                || f.contains(GhostFlags::LOCK_READ_STORIES))
            && (f.contains(GhostFlags::SUPPRESS_ONLINE_PACKETS)
                || f.contains(GhostFlags::LOCK_ONLINE_PACKETS))
            && (f.contains(GhostFlags::SUPPRESS_UPLOAD_PROGRESS)
                || f.contains(GhostFlags::LOCK_UPLOAD_PROGRESS))
            && (f.contains(GhostFlags::SEND_OFFLINE_AFTER_ONLINE)
                || f.contains(GhostFlags::LOCK_OFFLINE_AFTER_ONLINE))
    }

    /// Toggles master Ghost Mode for `account` (`None` = global) while preserving Shift-locks.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] if inserting a new per-account profile exceeds the 64 cap.
    pub fn set_master_ghost(
        &mut self,
        account: Option<AccountId>,
        target: ToggleState,
    ) -> Result<GhostFlags, CoreError> {
        let scope_key = self.resolve_scope_key(account);
        let mut profile = self.profile_for_scope(scope_key);
        let next_flags = profile.flags.apply_master_toggle(target);
        self.bump_revisions_for_diff(scope_key, profile.flags, next_flags);
        profile.flags = next_flags;
        self.store_profile_for_scope(scope_key, profile)?;
        Ok(next_flags)
    }

    /// Updates exact [`GhostFlags`] (e.g. individual packet switch or Shift-lock toggle).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] if inserting a new per-account profile exceeds 64 overrides.
    pub fn set_flags(
        &mut self,
        account: Option<AccountId>,
        flags: GhostFlags,
    ) -> Result<(), CoreError> {
        let scope_key = self.resolve_scope_key(account);
        let mut profile = self.profile_for_scope(scope_key);
        self.bump_revisions_for_diff(scope_key, profile.flags, flags);
        profile.flags = flags;
        self.store_profile_for_scope(scope_key, profile)
    }

    /// Updates full [`GhostProfile`] for global (`None`) or a specific account (max 64 overrides).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] when exceeding [`MAX_GHOST_ACCOUNT_PROFILES`].
    pub fn set_profile(
        &mut self,
        account: Option<AccountId>,
        profile: GhostProfile,
    ) -> Result<(), CoreError> {
        let old = self.profile_for_scope(account);
        self.bump_revisions_for_diff(account, old.flags, profile.flags);
        self.store_profile_for_scope(account, profile)
    }

    /// Returns whether read receipts (`readHistory`/`readMentions`/`readReactions`/`views++`) are suppressed.
    pub fn suppress_read_messages(&self, account: AccountId) -> bool {
        self.effective_profile(Some(account))
            .flags
            .contains(GhostFlags::SUPPRESS_READ_MESSAGES)
    }

    /// Returns whether story view receipts (`stories.readStories`) are suppressed.
    pub fn suppress_read_stories(&self, account: AccountId) -> bool {
        self.effective_profile(Some(account))
            .flags
            .contains(GhostFlags::SUPPRESS_READ_STORIES)
    }

    /// Returns whether online presence packets (`updateStatus(offline: false)`) are suppressed.
    pub fn suppress_online_packets(&self, account: AccountId) -> bool {
        self.effective_profile(Some(account))
            .flags
            .contains(GhostFlags::SUPPRESS_ONLINE_PACKETS)
    }

    /// Returns whether upload/typing/animated-emoji watching actions are suppressed.
    pub fn suppress_upload_progress(&self, account: AccountId) -> bool {
        self.effective_profile(Some(account))
            .flags
            .contains(GhostFlags::SUPPRESS_UPLOAD_PROGRESS)
    }

    /// Returns whether `LuxuryWorker` should emit an offline status packet after online leaks.
    pub fn wants_offline_after_online(&self, account: AccountId) -> bool {
        self.effective_profile(Some(account))
            .flags
            .contains(GhostFlags::SEND_OFFLINE_AFTER_ONLINE)
    }

    /// Resolves whether a message should be sent silently (`silent = true`).
    pub fn should_send_without_sound(
        &self,
        account: AccountId,
        override_policy: SendSoundOverride,
        mandate: ChatSilenceMandate,
    ) -> bool {
        if mandate == ChatSilenceMandate::MandatesSilence {
            return true;
        }
        match override_policy {
            SendSoundOverride::ForceSilent => true,
            SendSoundOverride::UseDefault => {
                let profile = self.effective_profile(Some(account));
                match profile.send_without_sound {
                    GhostSendWithoutSound::InGhostMode => Self::is_ghost_active(profile.flags),
                    GhostSendWithoutSound::Always => true,
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Returns `true` when UI may offer the `SendWithSound` (`ignoreGhostSilent`) override.
    pub const fn can_offer_send_with_sound(mandate: ChatSilenceMandate) -> bool {
        matches!(mandate, ChatSilenceMandate::Normal)
    }

    /// Computes Ghost `schedule_date` (`+12s` / file-size / proxy) or `None` when excluded.
    ///
    /// Enforces ALL exclusions: quick replies, welcome templates, view-once TTL media,
    /// TON stake dice, ephemeral bot commands, and already-scheduled messages.
    pub fn apply_ghost_scheduling(
        &self,
        account: AccountId,
        input: GhostScheduleInput,
        now_unix: i64,
    ) -> Option<i64> {
        if input.kind != GhostScheduleKind::Regular || input.existing_schedule_date.is_some() {
            return None;
        }
        let profile = self.effective_profile(Some(account));
        if !Self::is_ghost_active(profile.flags)
            || profile.read_behavior != GhostReadBehavior::UseScheduledMessages
        {
            return None;
        }

        let mut delay_secs = if input.total_file_bytes == 0 {
            GHOST_BASE_SCHEDULE_DELAY_SECS
        } else {
            // Exact integer equivalent of: 12 + ceil(max(6.0, ceil(bytes / 1024^2 * 0.7))) + 1
            let scaled = input
                .total_file_bytes
                .saturating_mul(7)
                .div_ceil(10 * 1024 * 1024)
                .max(6);
            let scaled_i64 = i64::try_from(scaled).unwrap_or(3600);
            GHOST_BASE_SCHEDULE_DELAY_SECS
                .saturating_add(scaled_i64)
                .saturating_add(1)
        };

        if input.proxy == ProxyPresence::Proxied {
            delay_secs = (delay_secs.saturating_mul(6).saturating_add(4)) / 5;
        }
        Some(now_unix.saturating_add(delay_secs))
    }

    /// Returns `true` when opening a story should prompt to temporarily enable Ghost Mode.
    pub fn should_suggest_ghost_for_story(&self, account: AccountId) -> bool {
        let profile = self.effective_profile(Some(account));
        profile.suggest_before_story
            && !profile.flags.contains(GhostFlags::SUPPRESS_READ_STORIES)
            && !profile.flags.contains(GhostFlags::LOCK_READ_STORIES)
            && !Self::is_ghost_active(profile.flags)
    }

    /// Temporarily enables Ghost Mode for story viewing and captures exact prior flags/locks.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] if storing the temporary override hits the 64-profile cap.
    pub fn enter_story_ghost(
        &mut self,
        account: AccountId,
    ) -> Result<GhostStoryRestoreSnapshot, CoreError> {
        let _ = self.exit_story_ghost();
        let scope_key = self.resolve_scope_key(Some(account));
        let prior_flags = self.profile_for_scope(scope_key).flags;
        let next_flags = self.set_master_ghost(Some(account), ToggleState::Enabled)?;
        let snapshot = GhostStoryRestoreSnapshot {
            account,
            prior_flags,
        };
        let revisions = self.revisions.get(&scope_key).copied().unwrap_or([0; 5]);
        self.story_session = Some(StoryGhostSession {
            snapshot,
            applied_flags: next_flags,
            revisions,
        });
        Ok(snapshot)
    }

    /// Restores exact prior flags & Shift-locks captured before entering the story viewer.
    ///
    /// Preserves any flag that was Shift-locked or manually adjusted while the story was open.
    pub fn exit_story_ghost(&mut self) -> Option<GhostFlags> {
        let session = self.story_session.take()?;
        let scope_key = self.resolve_scope_key(Some(session.snapshot.account));
        let mut profile = self.profile_for_scope(scope_key);
        let current_revisions = self.revisions.get(&scope_key).copied().unwrap_or([0; 5]);
        let mut restored = profile.flags;

        for (ix, (flag, lock)) in FLAG_PAIRS.iter().enumerate() {
            if !profile.flags.contains(*lock)
                && profile.flags.contains(*flag) == session.applied_flags.contains(*flag)
                && current_revisions[ix] == session.revisions[ix]
            {
                restored.set(*flag, session.snapshot.prior_flags.contains(*flag));
            }
        }
        self.bump_revisions_for_diff(scope_key, profile.flags, restored);
        profile.flags = restored;
        let _ = self.store_profile_for_scope(scope_key, profile);
        Some(restored)
    }

    /// Returns whether `MarkReadAfterAction` should mark `peer` read on user interaction.
    pub fn should_mark_read_after_action(&self, account: AccountId) -> bool {
        let profile = self.effective_profile(Some(account));
        profile.read_behavior == GhostReadBehavior::MarkReadAfterAction
            && profile.flags.contains(GhostFlags::SUPPRESS_READ_MESSAGES)
    }

    fn resolve_scope_key(&self, account: Option<AccountId>) -> Option<AccountId> {
        if self.use_global_profile {
            None
        } else {
            account
        }
    }

    fn profile_for_scope(&self, scope_key: Option<AccountId>) -> GhostProfile {
        match scope_key {
            Some(acc) => self
                .config
                .per_account
                .get(&acc)
                .copied()
                .unwrap_or(self.config.global),
            None => self.config.global,
        }
    }

    fn store_profile_for_scope(
        &mut self,
        scope_key: Option<AccountId>,
        profile: GhostProfile,
    ) -> Result<(), CoreError> {
        if let Some(acc) = scope_key {
            if !self.config.per_account.contains_key(&acc)
                && self.config.per_account.len() >= MAX_GHOST_ACCOUNT_PROFILES
            {
                return Err(CoreError::Domain(DomainError::AccountLimitExceeded {
                    max: MAX_GHOST_ACCOUNT_PROFILES,
                }));
            }
            self.config.per_account.insert(acc, profile);
            Ok(())
        } else {
            self.config.global = profile;
            Ok(())
        }
    }

    fn bump_revisions_for_diff(
        &mut self,
        scope_key: Option<AccountId>,
        before: GhostFlags,
        after: GhostFlags,
    ) {
        let entry = self.revisions.entry(scope_key).or_insert([0; 5]);
        for (ix, (flag, _lock)) in FLAG_PAIRS.iter().enumerate() {
            if before.contains(*flag) != after.contains(*flag) {
                entry[ix] = entry[ix].saturating_add(1);
            }
        }
    }
}

/// Selects global (`0`) vs per-account Ghost Mode profile storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant Ghost profile scope switch"
)]
pub enum GhostScopeMode {
    /// Share one global Ghost profile across accounts.
    Global,
    /// Maintain per-account Ghost profiles (up to 64).
    PerAccount,
}
