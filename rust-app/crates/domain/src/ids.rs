//! Strongly typed, validated domain identifiers and epoch markers.

use core::fmt;
use std::num::{NonZeroI64, NonZeroU16};

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Validated positive Telegram account / user identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct AccountId(NonZeroI64);

impl AccountId {
    /// Telegram's official service notification peer ID (`777000`), forbidden to plugins.
    pub const SERVICE_PEER_RAW: i64 = 777_000;

    /// Constructs a validated positive [`AccountId`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidId`] when `raw <= 0`.
    pub fn try_new(raw: i64) -> Result<Self, DomainError> {
        if raw <= 0 {
            return Err(DomainError::InvalidId {
                kind: "account",
                value: raw,
            });
        }
        let nz = NonZeroI64::new(raw).ok_or(DomainError::InvalidId {
            kind: "account",
            value: raw,
        })?;
        Ok(Self(nz))
    }

    /// Returns the raw signed 64-bit Telegram user ID.
    pub const fn get(self) -> i64 {
        self.0.get()
    }
}

impl fmt::Display for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Classification of a Telegram peer derived from its numeric ID convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum PeerKind {
    /// Individual user or bot peer (positive Bot API ID).
    User,
    /// Legacy basic group chat (negative non-channel Bot API ID).
    BasicGroup,
    /// Supergroup or broadcast channel (`-100...` Bot API ID).
    ChannelOrSupergroup,
}

/// Validated non-zero Telegram peer identifier (Bot API signed encoding).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct PeerId(NonZeroI64);

impl PeerId {
    const CHANNEL_PREFIX_OFFSET: i64 = -1_000_000_000_000;

    /// Constructs a validated non-zero [`PeerId`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidId`] when `raw == 0`.
    pub fn try_new(raw: i64) -> Result<Self, DomainError> {
        NonZeroI64::new(raw)
            .map(Self)
            .ok_or(DomainError::InvalidId {
                kind: "peer",
                value: raw,
            })
    }

    /// Returns the signed Bot API peer identifier.
    pub const fn get(self) -> i64 {
        self.0.get()
    }

    /// Infers the Telegram peer category from the signed Bot API representation.
    pub const fn kind(self) -> PeerKind {
        let raw = self.0.get();
        if raw > 0 {
            PeerKind::User
        } else if raw <= Self::CHANNEL_PREFIX_OFFSET {
            PeerKind::ChannelOrSupergroup
        } else {
            PeerKind::BasicGroup
        }
    }

    /// Returns whether this peer is the Telegram service chat (`777000`).
    pub const fn is_service_notifications(self) -> bool {
        self.0.get() == AccountId::SERVICE_PEER_RAW
    }
}

impl fmt::Display for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Signed Telegram message identifier (positive for server IDs, negative for local pending IDs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct MsgId(NonZeroI64);

impl MsgId {
    /// Constructs a validated non-zero [`MsgId`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidId`] when `raw == 0`.
    pub fn try_new(raw: i64) -> Result<Self, DomainError> {
        NonZeroI64::new(raw)
            .map(Self)
            .ok_or(DomainError::InvalidId {
                kind: "message",
                value: raw,
            })
    }

    /// Returns the raw signed message number.
    pub const fn get(self) -> i64 {
        self.0.get()
    }

    /// Returns whether this identifier represents a client-local pending outgoing message.
    pub const fn is_local_pending(self) -> bool {
        self.0.get() < 0
    }
}

impl fmt::Display for MsgId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Globally unique message key matching Telegram's `FullMsgId(peer, msg)` invariant.
///
/// Keying by both fields prevents collisions when migrated supergroups share numeric IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FullMsgId {
    /// Owning dialog or source channel peer.
    pub peer: PeerId,
    /// Signed message number within `peer`.
    pub msg: MsgId,
}

impl FullMsgId {
    /// Creates a composite [`FullMsgId`].
    pub const fn new(peer: PeerId, msg: MsgId) -> Self {
        Self { peer, msg }
    }
}

/// Validated non-negative forum topic identifier (`0` denotes no topic / root fallback).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[repr(transparent)]
pub struct TopicId(i32);

impl TopicId {
    /// Sentinel representing topicless or legacy rows (`topicId == 0`).
    pub const NONE: Self = Self(0);
    /// Telegram's General topic root message ID (`kGeneralId = 1`).
    pub const GENERAL: Self = Self(1);

    /// Constructs a validated non-negative [`TopicId`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidId`] when `raw < 0`.
    pub fn try_new(raw: i32) -> Result<Self, DomainError> {
        if raw < 0 {
            return Err(DomainError::InvalidId {
                kind: "topic",
                value: i64::from(raw),
            });
        }
        Ok(Self(raw))
    }

    /// Returns the raw topic integer (`0` when topicless).
    pub const fn get(self) -> i32 {
        self.0
    }
}

/// Telegram datacenter cluster role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DcCluster {
    /// Primary RPC and update stream cluster.
    Main,
    /// Dedicated media upload/download cluster (`-1` WebSocket suffix).
    Media,
}

/// Validated Telegram datacenter identifier (`1..=5` or CDN/special `203`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct DcId(NonZeroU16);

impl DcId {
    /// Primary production DC count (`1..=5`).
    pub const DC1: Self = Self(NonZeroU16::new(1).expect("1 is non-zero"));
    /// Special/media DC `203`.
    pub const DC203: Self = Self(NonZeroU16::new(203).expect("203 is non-zero"));

    /// Constructs a validated [`DcId`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidId`] when `raw == 0` or outside known DC range (`1..=5 | 203`).
    pub fn try_new(raw: u16) -> Result<Self, DomainError> {
        match raw {
            1..=5 | 203 => NonZeroU16::new(raw)
                .map(Self)
                .ok_or(DomainError::InvalidId {
                    kind: "dc",
                    value: i64::from(raw),
                }),
            _ => Err(DomainError::InvalidId {
                kind: "dc",
                value: i64::from(raw),
            }),
        }
    }

    /// Returns the numeric DC ID.
    pub const fn get(self) -> u16 {
        self.0.get()
    }
}

/// Sanitized local profile / session slot key (`[a-z0-9_-]`, max 64 chars, never leaks secret bytes in `Debug`).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SessionKeyId(String);

impl SessionKeyId {
    /// Maximum allowed length for a profile key name (`-key <name>`).
    pub const MAX_LEN: usize = 64;

    /// Validates and constructs a [`SessionKeyId`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidLength`] or [`DomainError::InvalidId`] if empty, oversized,
    /// or containing characters outside `[A-Za-z0-9_-]`.
    pub fn try_new(raw: &str) -> Result<Self, DomainError> {
        if raw.is_empty() || raw.len() > Self::MAX_LEN {
            return Err(DomainError::InvalidLength {
                field: "session_key_id",
                actual: raw.len(),
                min: 1,
                max: Self::MAX_LEN,
            });
        }
        if !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(DomainError::InvalidLength {
                field: "session_key_id_charset",
                actual: raw.len(),
                min: 1,
                max: Self::MAX_LEN,
            });
        }
        Ok(Self(raw.to_ascii_lowercase()))
    }

    /// Default primary session key (`"data"` matching `cDataFile()`).
    pub fn default_profile() -> Self {
        Self("data".to_owned())
    }

    /// Returns the sanitized lowercase key string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SessionKeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SessionKeyId({})", self.0)
    }
}

/// Monotonic generation counter for invalidating memoized regex filter verdicts in `O(1)`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[repr(transparent)]
pub struct FilterEpoch(u64);

impl FilterEpoch {
    /// Initial epoch (`0`).
    pub const INITIAL: Self = Self(0);

    /// Returns the raw epoch counter.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Advances to the next generation epoch using wrapping increment.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}
