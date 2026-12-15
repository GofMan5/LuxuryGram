//! Regex/lookaround filters (`25 ms` budget), Rayon batching, Shadow Ban (`65536` cap),
//! and script-safe `filter_zalgo`.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fancy_regex::{Regex as FancyRegex, RegexOptionsBuilder};
use foldhash::{HashMap, HashMapExt, HashSet, HashSetExt};
use luxurygram_domain::{
    AccountId, FilterEpoch, FullMsgId, MsgFlags, PeerId, RegexFilterSpec, ToggleState,
};
use parking_lot::Mutex;
use rayon::prelude::*;
use regex::{Regex, RegexBuilder};

use crate::error::CoreError;
pub use crate::filters_backup::{
    FILTER_BACKUP_VERSION, FilterImportOutcome, ImportRejections, MAX_FILTER_BACKUP_BYTES,
    MAX_FILTER_BACKUP_ENTRIES, MAX_PATTERN_CHARS, export_filters_json_v2, format_filter_uuid,
    import_filters_json_v2, parse_filter_uuid, publish_to_dpaste,
};
pub use crate::filters_zalgo::{MAX_SHADOW_BAN_IDS, ShadowBanSet, filter_zalgo};

/// Per-message regex evaluation soft budget (`25 ms` matching `kRegexEvaluationBudgetMs`).
pub const REGEX_EVALUATION_BUDGET: Duration = Duration::from_millis(25);

/// Maximum cached filter verdicts before bounded eviction (`65536`).
pub const MAX_CACHED_FILTER_VERDICTS: usize = 65_536;

#[derive(Debug, Clone)]
enum CompiledMatcher {
    Dfa(Regex),
    Fancy(FancyRegex),
}

#[derive(Debug, Clone)]
struct CompiledRule {
    id: u64,
    reversed: bool,
    matcher: CompiledMatcher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatchStatus {
    Matched,
    NoMatch,
    BudgetExhausted,
}

impl CompiledRule {
    fn compile(spec: &RegexFilterSpec) -> Result<Self, CoreError> {
        if spec.pattern.is_empty() || spec.pattern.chars().count() > MAX_PATTERN_CHARS {
            return Err(CoreError::Filter(
                "pattern is empty or exceeds 1024 characters".to_owned(),
            ));
        }

        let dfa = RegexBuilder::new(&spec.pattern)
            .case_insensitive(spec.case_insensitive)
            .multi_line(true)
            .size_limit(1024 * 1024)
            .build();

        let matcher = if let Ok(re) = dfa {
            CompiledMatcher::Dfa(re)
        } else {
            let mut builder = RegexOptionsBuilder::new();
            builder
                .case_insensitive(spec.case_insensitive)
                .multi_line(true)
                .backtrack_limit(100_000)
                .delegate_size_limit(1024 * 1024);
            let fancy = builder
                .build(spec.pattern.clone())
                .map_err(|err| CoreError::Filter(err.to_string()))?;
            CompiledMatcher::Fancy(fancy)
        };

        Ok(Self {
            id: spec.id,
            reversed: spec.reversed,
            matcher,
        })
    }

    fn matches(&self, text: &str) -> MatchStatus {
        let found = match &self.matcher {
            CompiledMatcher::Dfa(re) => re.is_match(text),
            CompiledMatcher::Fancy(re) => match re.is_match(text) {
                Ok(hit) => hit,
                Err(_) => return MatchStatus::BudgetExhausted,
            },
        };
        let triggered = (!self.reversed && found) || (self.reversed && !found);
        if triggered {
            MatchStatus::Matched
        } else {
            MatchStatus::NoMatch
        }
    }
}

/// Telegram-blocked status flags for sender & forwarded origin (`HIDE_FROM_BLOCKED`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant blocked peer status"
)]
pub enum TelegramBlockedStatus {
    /// Peer is not blocked in Telegram.
    NotBlocked,
    /// Peer is blocked in Telegram.
    Blocked,
}

/// Evaluation input for a single message (or album group) inside [`FilterEngine`].
#[derive(Debug, Clone)]
pub struct FilterMessageInput<'a> {
    /// Owning account.
    pub account: AccountId,
    /// Composite `(dialog, msg_id)` key for epoch memoization.
    pub msg_id: FullMsgId,
    /// Owning dialog/chat peer ID.
    pub dialog_peer: PeerId,
    /// Actual message sender peer ID.
    pub sender: PeerId,
    /// Sender Telegram-blocked status.
    pub sender_blocked: TelegramBlockedStatus,
    /// Original sender peer ID if forwarded.
    pub forwarded_from: Option<PeerId>,
    /// Forwarded original sender Telegram-blocked status.
    pub forwarded_blocked: TelegramBlockedStatus,
    /// Message flags (`MsgFlags::OUTGOING` exempts self messages).
    pub flags: MsgFlags,
    /// Extracted message + URL + button text + `<type>` tag.
    pub text: &'a str,
}

/// Verdict returned by [`FilterEngine::evaluate_message`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterVerdict {
    /// Whether the message/preview must be hidden in timeline, previews, and screen readers.
    pub hidden: bool,
    /// Whether the regex budget (`25 ms` / backtrack limit) was exceeded and cached unfiltered.
    pub timed_out: bool,
}

#[derive(Debug, Clone, Default)]
struct CompiledTable {
    epoch: FilterEpoch,
    shared: Vec<CompiledRule>,
    by_dialog: HashMap<PeerId, Vec<CompiledRule>>,
    exclusions_by_dialog: HashMap<PeerId, HashSet<u64>>,
}

/// High-throughput filter engine combining `regex` DFA, `fancy-regex` lookarounds,
/// `25 ms` budget memoization, `ShadowBanSet`, and script-safe Zalgo sanitization.
#[derive(Debug)]
pub struct FilterEngine {
    filters_enabled: ToggleState,
    filters_in_chats: ToggleState,
    hide_from_blocked: ToggleState,
    zalgo_enabled: ToggleState,
    eval_budget: Duration,
    specs: Vec<RegexFilterSpec>,
    table: Arc<CompiledTable>,
    shadow_bans: ShadowBanSet,
    revealed_dialogs: HashSet<(AccountId, PeerId)>,
    cache: Mutex<HashMap<(FilterEpoch, AccountId, FullMsgId), FilterVerdict>>,
}

impl Default for FilterEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl FilterEngine {
    /// Creates an initialized empty [`FilterEngine`] with `25 ms` evaluation budget.
    pub fn new() -> Self {
        Self {
            filters_enabled: ToggleState::Disabled,
            filters_in_chats: ToggleState::Enabled,
            hide_from_blocked: ToggleState::Disabled,
            zalgo_enabled: ToggleState::Enabled,
            eval_budget: REGEX_EVALUATION_BUDGET,
            specs: Vec::new(),
            table: Arc::new(CompiledTable::default()),
            shadow_bans: ShadowBanSet::new(),
            revealed_dialogs: HashSet::new(),
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Configures master filter & moderation switches.
    pub fn configure_switches(
        &mut self,
        filters_enabled: ToggleState,
        filters_in_chats: ToggleState,
        hide_from_blocked: ToggleState,
        zalgo_enabled: ToggleState,
    ) {
        self.filters_enabled = filters_enabled;
        self.filters_in_chats = filters_in_chats;
        self.hide_from_blocked = hide_from_blocked;
        self.zalgo_enabled = zalgo_enabled;
    }

    /// Overrides the per-message evaluation time budget (defaults to `25 ms`).
    pub fn set_eval_budget(&mut self, budget: Duration) {
        self.eval_budget = budget;
    }

    /// Returns the current [`FilterEpoch`] invalidated on every filter rule reload.
    pub fn epoch(&self) -> FilterEpoch {
        self.table.epoch
    }

    /// Returns whether `spec` compiles cleanly under `regex` or `fancy-regex`.
    pub fn validates_pattern(spec: &RegexFilterSpec) -> bool {
        CompiledRule::compile(spec).is_ok()
    }

    /// Replaces active regex rules, recompiles matchers, and advances [`FilterEpoch`] in `O(1)`.
    pub fn reload_rules(&mut self, specs: Vec<RegexFilterSpec>) {
        let next_epoch = self.table.epoch.next();
        let mut shared = Vec::new();
        let mut by_dialog: HashMap<PeerId, Vec<CompiledRule>> = HashMap::new();
        let mut exclusions_by_dialog: HashMap<PeerId, HashSet<u64>> = HashMap::new();

        for spec in &specs {
            if !spec.enabled {
                continue;
            }
            let Ok(compiled) = CompiledRule::compile(spec) else {
                tracing::warn!(filter_id = spec.id, "skipping uncompilable regex filter");
                continue;
            };
            if let Some(dialog) = spec.dialog_scope {
                by_dialog.entry(dialog).or_default().push(compiled);
            } else {
                for &excluded_peer in &spec.excluded_dialogs {
                    exclusions_by_dialog
                        .entry(excluded_peer)
                        .or_default()
                        .insert(spec.id);
                }
                shared.push(compiled);
            }
        }

        self.specs = specs;
        self.table = Arc::new(CompiledTable {
            epoch: next_epoch,
            shared,
            by_dialog,
            exclusions_by_dialog,
        });
        self.cache.lock().clear();
    }

    /// Returns all stored [`RegexFilterSpec`] rules.
    pub fn specs(&self) -> &[RegexFilterSpec] {
        &self.specs
    }

    /// Mutable access to the bounded [`ShadowBanSet`] (`65536` ID cap).
    pub fn shadow_bans_mut(&mut self) -> &mut ShadowBanSet {
        &mut self.shadow_bans
    }

    /// Read-only access to [`ShadowBanSet`].
    pub const fn shadow_bans(&self) -> &ShadowBanSet {
        &self.shadow_bans
    }

    /// Toggles temporary "Show filtered messages" visibility for `(account, dialog)`.
    pub fn set_dialog_filtered_visible(
        &mut self,
        account: AccountId,
        dialog: PeerId,
        visibility: ToggleState,
    ) {
        match visibility {
            ToggleState::Enabled => {
                self.revealed_dialogs.insert((account, dialog));
            }
            ToggleState::Disabled => {
                self.revealed_dialogs.remove(&(account, dialog));
            }
        }
    }

    /// Evaluates a single message with outgoing/1-on-1 exemptions, shadow-ban, and `25 ms` budget.
    pub fn evaluate_message(&self, input: &FilterMessageInput<'_>) -> FilterVerdict {
        if !self.filters_enabled.is_enabled() || input.flags.contains(MsgFlags::OUTGOING) {
            return FilterVerdict {
                hidden: false,
                timed_out: false,
            };
        }
        if self
            .revealed_dialogs
            .contains(&(input.account, input.dialog_peer))
        {
            return FilterVerdict {
                hidden: false,
                timed_out: false,
            };
        }

        if self.is_sender_or_forward_blocked(input) {
            return FilterVerdict {
                hidden: true,
                timed_out: false,
            };
        }

        let key = (self.table.epoch, input.account, input.msg_id);
        if let Some(&cached) = self.cache.lock().get(&key) {
            return cached;
        }

        let verdict =
            evaluate_rules_with_budget(&self.table, input, self.filters_in_chats, self.eval_budget);

        let mut cache = self.cache.lock();
        if cache.len() >= MAX_CACHED_FILTER_VERDICTS {
            cache.clear();
        }
        cache.insert(key, verdict);
        verdict
    }

    /// Evaluates a slice of messages in parallel on `pool` using Rayon.
    pub fn evaluate_batch(
        &self,
        pool: &rayon::ThreadPool,
        inputs: &[FilterMessageInput<'_>],
    ) -> Vec<FilterVerdict> {
        if !self.filters_enabled.is_enabled() || inputs.is_empty() {
            return vec![
                FilterVerdict {
                    hidden: false,
                    timed_out: false,
                };
                inputs.len()
            ];
        }
        pool.install(|| {
            inputs
                .par_iter()
                .map(|item| self.evaluate_message(item))
                .collect()
        })
    }

    /// Returns sanitized text when `filter_zalgo` is active, preserving legitimate scripts.
    pub fn sanitize_display_text<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if !self.zalgo_enabled.is_enabled() {
            return Cow::Borrowed(text);
        }
        filter_zalgo(text)
    }

    fn is_sender_or_forward_blocked(&self, input: &FilterMessageInput<'_>) -> bool {
        let not_one_on_one = input.sender != input.dialog_peer;
        if not_one_on_one {
            if self.shadow_bans.contains(input.sender) {
                return true;
            }
            if self.hide_from_blocked.is_enabled()
                && input.sender_blocked == TelegramBlockedStatus::Blocked
            {
                return true;
            }
        }
        if let Some(orig) = input.forwarded_from {
            if self.shadow_bans.contains(orig) {
                return true;
            }
            if self.hide_from_blocked.is_enabled()
                && input.forwarded_blocked == TelegramBlockedStatus::Blocked
            {
                return true;
            }
        }
        false
    }
}

fn evaluate_rules_with_budget(
    table: &CompiledTable,
    input: &FilterMessageInput<'_>,
    shared_in_chats: ToggleState,
    budget: Duration,
) -> FilterVerdict {
    if input.text.is_empty() {
        return FilterVerdict {
            hidden: false,
            timed_out: false,
        };
    }

    let start = Instant::now();
    if let Some(dialog_rules) = table.by_dialog.get(&input.dialog_peer) {
        for rule in dialog_rules {
            if start.elapsed() >= budget {
                return FilterVerdict {
                    hidden: false,
                    timed_out: true,
                };
            }
            match rule.matches(input.text) {
                MatchStatus::Matched => {
                    return FilterVerdict {
                        hidden: true,
                        timed_out: false,
                    };
                }
                MatchStatus::BudgetExhausted => {
                    return FilterVerdict {
                        hidden: false,
                        timed_out: true,
                    };
                }
                MatchStatus::NoMatch => {}
            }
        }
    }

    let is_broadcast = matches!(
        input.dialog_peer.kind(),
        luxurygram_domain::PeerKind::ChannelOrSupergroup
    );
    if (shared_in_chats.is_enabled() || is_broadcast) && !table.shared.is_empty() {
        let excluded = table.exclusions_by_dialog.get(&input.dialog_peer);
        for rule in &table.shared {
            if excluded.is_some_and(|set| set.contains(&rule.id)) {
                continue;
            }
            if start.elapsed() >= budget {
                return FilterVerdict {
                    hidden: false,
                    timed_out: true,
                };
            }
            match rule.matches(input.text) {
                MatchStatus::Matched => {
                    return FilterVerdict {
                        hidden: true,
                        timed_out: false,
                    };
                }
                MatchStatus::BudgetExhausted => {
                    return FilterVerdict {
                        hidden: false,
                        timed_out: true,
                    };
                }
                MatchStatus::NoMatch => {}
            }
        }
    }

    FilterVerdict {
        hidden: false,
        timed_out: false,
    }
}
