//! Server-only per-peer presence state machine (`PresenceTracker`) rejecting stale status
//! packets and severing open online sessions cleanly across network drops and system sleep.

/// Wall-clock forward jump threshold (seconds) indicating system sleep/hibernation.
pub const SLEEP_GAP_THRESHOLD_SECS: i64 = 60;

/// Genuine server-reported `MTPUserStatus` observation (`PresenceTracker` input).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ServerUserStatus {
    /// `userStatusOnline(expires)`
    Online {
        /// Server expiration timestamp (Unix seconds).
        expires_unix: i64,
    },
    /// `userStatusOffline(was_online)`
    Offline {
        /// Exact server `was_online` timestamp (Unix seconds).
        was_online_unix: i64,
    },
    /// `userStatusRecently` / `LastWeek` / `LastMonth` / `Empty` (approximate, not exact online).
    ApproximateHidden,
}

/// State transition emitted by [`PresenceTracker::observe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant online/offline transition"
)]
pub enum PresenceTransition {
    /// Peer transitioned into an observed online state at `at_unix`.
    CameOnline {
        /// Server observation timestamp.
        at_unix: i64,
    },
    /// Peer transitioned into an observed offline state at `was_online_unix`.
    WentOffline {
        /// Server `was_online` timestamp.
        was_online_unix: i64,
    },
}

/// Controls whether Watcher presence tracking is allowed for a peer (`!self && !bot && !service`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed two-variant Watcher tracking gate"
)]
pub enum TrackingPermission {
    /// Tracking disabled (setting off, locked without opt-in, or bot/self/service user).
    Blocked,
    /// Tracking enabled for genuine server status updates.
    Allowed,
}

/// Server-only per-user presence tracker matching `LuxuryFeatures::Watch::PresenceTracker`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresenceTracker {
    online: Option<bool>,
    start_unix: Option<i64>,
}

impl PresenceTracker {
    /// Creates a fresh uninitialized [`PresenceTracker`].
    pub const fn new() -> Self {
        Self {
            online: None,
            start_unix: None,
        }
    }

    /// Breaks session continuity on disconnect, `MTProto` reset, or system sleep.
    pub fn reset(&mut self) {
        self.online = None;
        self.start_unix = None;
    }

    /// Returns the observed start timestamp if currently online.
    pub const fn start_unix(&self) -> Option<i64> {
        self.start_unix
    }

    /// Processes a genuine server [`ServerUserStatus`] at `now_unix`.
    ///
    /// Rejects stale `was_online < start_unix` snapshots when `now_unix >= start_unix`,
    /// never fabricates transitions from client UI guesses, and breaks continuity when disabled.
    pub fn observe(
        &mut self,
        status: ServerUserStatus,
        tracking_state: TrackingPermission,
        now_unix: i64,
    ) -> Option<PresenceTransition> {
        if tracking_state != TrackingPermission::Allowed {
            self.reset();
            return None;
        }

        match status {
            ServerUserStatus::ApproximateHidden => {
                self.reset();
                None
            }
            ServerUserStatus::Online { expires_unix } => {
                let is_online = expires_unix > now_unix;
                if !is_online {
                    self.reset();
                    return None;
                }
                if self.online == Some(true) {
                    return None;
                }
                self.online = Some(true);
                self.start_unix = Some(now_unix);
                Some(PresenceTransition::CameOnline { at_unix: now_unix })
            }
            ServerUserStatus::Offline { was_online_unix } => {
                if was_online_unix <= 0 || was_online_unix > now_unix {
                    self.reset();
                    return None;
                }
                if let Some(start) = self.start_unix
                    && was_online_unix < start
                    && now_unix >= start
                {
                    self.reset();
                    return None;
                }
                if self.online == Some(false) {
                    return None;
                }
                let first = self.online.is_none();
                self.online = Some(false);
                self.start_unix = None;
                if first {
                    None
                } else {
                    Some(PresenceTransition::WentOffline { was_online_unix })
                }
            }
        }
    }
}
