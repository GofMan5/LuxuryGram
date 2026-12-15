//! Multi-account orchestration (`100`/`200` cap), network power-off queueing, and local passcode.

use std::collections::VecDeque;

use compact_str::CompactString;
use foldhash::HashMap;
use luxurygram_domain::{
    AccountId, AccountNetworkPower, AccountProfile, DomainError, MAX_PREMIUM_ACCOUNTS,
    MAX_STANDARD_ACCOUNTS, PeerId, TopicId,
};

use crate::error::CoreError;
pub use crate::passcode::{
    LocalPasscodeManager, PasscodeStrengthFeedback, PausedRecordingDraft, UnlockOutcome,
    WRONG_PASSCODE_COOLDOWN_NS, evaluate_passcode_strength,
};

/// Maximum pending outbound actions buffered while an account is powered off.
pub const MAX_QUEUED_POWEROFF_ACTIONS: usize = 256;

/// Controls whether unread badges are exposed or hidden (`HIDE_NOTIFICATION_COUNTERS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant unread counter visibility toggle"
)]
pub enum CounterVisibility {
    /// Report actual unread totals.
    Visible,
    /// Suppress displayed counters to `0`.
    Hidden,
}

/// Outbound action queued while an account is in [`AccountNetworkPower::PoweredOff`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum QueuedAccountAction {
    /// Queued text message awaiting account power-on.
    SendText {
        /// Destination peer.
        peer: PeerId,
        /// Destination topic.
        topic: TopicId,
        /// UTF-8 message body.
        text: String,
    },
    /// Queued history page sync.
    SyncHistory {
        /// Target peer.
        peer: PeerId,
    },
    /// Generic deferred RPC marker.
    DeferredRpc {
        /// Symbolic operation name.
        operation: CompactString,
    },
}

/// Multi-account slot coordinator enforcing Telegram's `100` / `200` premium account limits.
#[derive(Debug, Clone, Default)]
pub struct MultiAccountManager {
    accounts: Vec<AccountProfile>,
    active_account: Option<AccountId>,
    queued_actions: HashMap<AccountId, VecDeque<QueuedAccountAction>>,
}

impl MultiAccountManager {
    /// Creates an empty multi-account registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Computes active maximum account limit: `min(premium_count + 100, 200)`.
    pub fn effective_account_cap(&self) -> usize {
        let premium_count = self.accounts.iter().filter(|a| a.is_premium).count();
        MAX_STANDARD_ACCOUNTS
            .saturating_add(premium_count)
            .min(MAX_PREMIUM_ACCOUNTS)
    }

    /// Inserts or updates an account profile while enforcing [`Self::effective_account_cap`].
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] with [`DomainError::AccountLimitExceeded`] if adding a new
    /// account would exceed the current standard/premium ceiling.
    pub fn upsert_account(&mut self, profile: AccountProfile) -> Result<(), CoreError> {
        if let Some(existing) = self.accounts.iter_mut().find(|a| a.id == profile.id) {
            *existing = profile;
            return Ok(());
        }
        let projected_premium = self
            .accounts
            .iter()
            .filter(|a| a.is_premium)
            .count()
            .saturating_add(usize::from(profile.is_premium));
        let cap = MAX_STANDARD_ACCOUNTS
            .saturating_add(projected_premium)
            .min(MAX_PREMIUM_ACCOUNTS);
        if self.accounts.len() >= cap {
            return Err(CoreError::Domain(DomainError::AccountLimitExceeded {
                max: self.effective_account_cap(),
            }));
        }
        let id = profile.id;
        self.accounts.push(profile);
        if self.active_account.is_none() {
            self.active_account = Some(id);
        }
        Ok(())
    }

    /// Removes an account slot and shifts active selection to the first remaining account if needed.
    pub fn remove_account(&mut self, id: AccountId) -> Option<AccountProfile> {
        let pos = self.accounts.iter().position(|a| a.id == id)?;
        let removed = self.accounts.remove(pos);
        self.queued_actions.remove(&id);
        if self.active_account == Some(id) {
            self.active_account = self.accounts.first().map(|a| a.id);
        }
        Some(removed)
    }

    /// Switches the active signed-in account.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] with [`DomainError::Unsupported`] if `id` is unknown.
    pub fn select_account(&mut self, id: AccountId) -> Result<(), CoreError> {
        if !self.accounts.iter().any(|a| a.id == id) {
            return Err(CoreError::Domain(DomainError::Unsupported {
                reason: "cannot select unknown account",
            }));
        }
        self.active_account = Some(id);
        Ok(())
    }

    /// Returns the currently selected account ID.
    pub const fn active_account(&self) -> Option<AccountId> {
        self.active_account
    }

    /// Returns all registered account profiles in display order.
    pub fn accounts(&self) -> &[AccountProfile] {
        &self.accounts
    }

    /// Returns the profile for `id`, if registered.
    pub fn get(&self, id: AccountId) -> Option<&AccountProfile> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// Updates the unread badge counter for `id`.
    pub fn set_unread_count(&mut self, id: AccountId, unread_count: u32) {
        if let Some(acc) = self.accounts.iter_mut().find(|a| a.id == id) {
            acc.unread_count = unread_count;
        }
    }

    /// Aggregates total unread messages across all accounts, respecting `visibility`.
    pub fn total_unread(&self, visibility: CounterVisibility) -> u32 {
        if visibility == CounterVisibility::Hidden {
            return 0;
        }
        self.accounts
            .iter()
            .fold(0_u32, |acc, item| acc.saturating_add(item.unread_count))
    }

    /// Returns whether `id` is currently powered off (`AccountNetworkPower::PoweredOff`).
    pub fn is_powered_off(&self, id: AccountId) -> bool {
        self.get(id)
            .is_some_and(|acc| acc.network_power == AccountNetworkPower::PoweredOff)
    }

    /// Toggles an account's network power and drains queued actions when brought back online.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Domain`] if `id` is not registered.
    pub fn set_network_power(
        &mut self,
        id: AccountId,
        power: AccountNetworkPower,
    ) -> Result<Vec<QueuedAccountAction>, CoreError> {
        let Some(acc) = self.accounts.iter_mut().find(|a| a.id == id) else {
            return Err(CoreError::Domain(DomainError::Unsupported {
                reason: "cannot toggle power for unknown account",
            }));
        };
        acc.network_power = power;
        if power == AccountNetworkPower::Online {
            let drained = self
                .queued_actions
                .remove(&id)
                .map(|q| q.into_iter().collect())
                .unwrap_or_default();
            Ok(drained)
        } else {
            Ok(Vec::new())
        }
    }

    /// Enqueues an action if `id` is powered off (`Ok(true)`), or signals immediate send (`Ok(false)`).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ChannelUnavailable`] if the per-account offline queue reaches capacity.
    pub fn queue_if_powered_off(
        &mut self,
        id: AccountId,
        action: QueuedAccountAction,
    ) -> Result<bool, CoreError> {
        if !self.is_powered_off(id) {
            return Ok(false);
        }
        let queue = self.queued_actions.entry(id).or_default();
        if queue.len() >= MAX_QUEUED_POWEROFF_ACTIONS {
            return Err(CoreError::ChannelUnavailable {
                channel: "account_power_off_queue",
                reason: "queued offline actions limit reached",
            });
        }
        queue.push_back(action);
        Ok(true)
    }

    /// Returns the number of queued actions waiting for `id` to power back on.
    pub fn queued_action_count(&self, id: AccountId) -> usize {
        self.queued_actions.get(&id).map_or(0, VecDeque::len)
    }

    /// Selects an active online account to borrow for proxy checks, or `None` when all are off.
    pub fn borrowing_account_for_proxy_check(&self) -> Option<AccountId> {
        if let Some(active) = self.active_account
            && !self.is_powered_off(active)
        {
            return Some(active);
        }
        self.accounts
            .iter()
            .find(|acc| acc.network_power == AccountNetworkPower::Online)
            .map(|acc| acc.id)
    }
}
