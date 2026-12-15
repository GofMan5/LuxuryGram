//! Local passcode `Argon2id` verification, `zxcvbn-translit` strength feedback,
//! `1500 ms` wrong-attempt cooldown, and paused voice/round draft preservation.

use std::sync::atomic::{AtomicU64, Ordering};

use argon2::{Algorithm, Argon2, Params, Version};
use compact_str::CompactString;
use luxurygram_domain::{PeerId, TopicId};
use luxurygram_zxcvbn_translit::map_word;
use zeroize::{Zeroize, Zeroizing};

use crate::error::CoreError;

/// Wrong passcode retry cooldown (`WrongPasscodeTimeout = 1500` ms).
pub const WRONG_PASSCODE_COOLDOWN_NS: u64 = 1_500_000_000;

static SALT_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Passcode strength score and Cyrillic-to-Latin transliteration warning from `zxcvbn-translit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasscodeStrengthFeedback {
    /// Strength level `0` (very weak) ..= `4` (strong).
    pub score: u8,
    /// Transliterated Latin form when Cyrillic characters were present.
    pub transliterated: Option<String>,
    /// Whether the passcode matched a common keyboard or transliterated dictionary pattern.
    pub dictionary_matched: bool,
    /// Human-readable guidance summary.
    pub summary: CompactString,
}

/// Evaluates local passcode strength with `luxurygram-zxcvbn-translit` Cyrillic folding.
pub fn evaluate_passcode_strength(passcode: &str) -> PasscodeStrengthFeedback {
    const COMMON_WORDS: [&str; 16] = [
        "password",
        "parol",
        "privet",
        "qwerty",
        "йцукен",
        "admin",
        "luxury",
        "telegram",
        "1234",
        "12345",
        "123456",
        "0000",
        "1111",
        "secret",
        "sekret",
        "passcode",
    ];

    let lower = passcode.to_lowercase();
    let translit = map_word(passcode.as_bytes());
    let translit_lower = translit.as_deref().map(str::to_ascii_lowercase);
    let has_non_ascii = !passcode.is_ascii();
    let dictionary_matched = COMMON_WORDS.iter().any(|word| {
        lower.contains(word)
            || translit_lower
                .as_deref()
                .is_some_and(|mapped| mapped.contains(word))
    });

    let char_count = passcode.chars().count();
    let has_digit = passcode.chars().any(|c| c.is_ascii_digit());
    let has_upper = passcode.chars().any(char::is_uppercase);
    let has_lower = passcode.chars().any(char::is_lowercase);
    let has_symbol = passcode.chars().any(|c| !c.is_alphanumeric());
    let class_count =
        u8::from(has_digit) + u8::from(has_upper) + u8::from(has_lower) + u8::from(has_symbol);

    let all_same = passcode
        .chars()
        .next()
        .is_some_and(|first| passcode.chars().all(|c| c == first));

    let raw_score = if char_count < 4 || all_same {
        0
    } else if dictionary_matched {
        1
    } else if char_count >= 12 && class_count >= 3 {
        4
    } else if char_count >= 8 && class_count >= 2 {
        3
    } else if char_count >= 6 {
        2
    } else {
        1
    };

    let summary = match raw_score {
        0 => CompactString::const_new("Passcode is too short or repetitive"),
        1 if dictionary_matched && has_non_ascii => {
            CompactString::const_new("Common Cyrillic/transliterated dictionary word detected")
        }
        1 => CompactString::const_new("Weak passcode: matches common sequence or short length"),
        2 => CompactString::const_new("Fair passcode: add length or mixed character classes"),
        3 => CompactString::const_new("Good passcode strength"),
        _ => CompactString::const_new("Strong passcode"),
    };

    PasscodeStrengthFeedback {
        score: raw_score,
        transliterated: if has_non_ascii { translit } else { None },
        dictionary_matched,
        summary,
    }
}

/// Active voice or round video recording draft preserved across passcode locks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PausedRecordingDraft {
    /// Target chat peer.
    pub peer: PeerId,
    /// Target forum topic.
    pub topic: TopicId,
    /// Recorded duration in milliseconds.
    pub duration_ms: u64,
    /// Whether this draft is a round video note (`true`) or voice message (`false`).
    pub is_video_note: bool,
}

/// Result of attempting to unlock the local passcode gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnlockOutcome {
    /// Passcode matched (or no passcode was configured).
    Unlocked,
    /// Rejected because the `1500 ms` cooldown from a previous wrong attempt is active.
    CooldownActive {
        /// Milliseconds remaining until the next attempt is accepted.
        remaining_ms: u64,
    },
    /// Passcode did not match; `1500 ms` cooldown started.
    WrongPasscode {
        /// Cooldown duration applied in milliseconds.
        cooldown_ms: u64,
    },
}

#[derive(Clone)]
struct PasscodeCredential {
    salt: [u8; 16],
    digest: [u8; 32],
}

impl Drop for PasscodeCredential {
    fn drop(&mut self) {
        self.salt.zeroize();
        self.digest.zeroize();
    }
}

/// Local passcode verification state with `Argon2id` hashing and `1500 ms` wrong-attempt cooldown.
pub struct LocalPasscodeManager {
    credential: Option<PasscodeCredential>,
    locked: bool,
    cooldown_until_ns: Option<u64>,
    paused_recording_draft: Option<PausedRecordingDraft>,
}

impl core::fmt::Debug for LocalPasscodeManager {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LocalPasscodeManager")
            .field("configured", &self.credential.is_some())
            .field("locked", &self.locked)
            .field("cooldown_active", &self.cooldown_until_ns.is_some())
            .field(
                "has_paused_recording",
                &self.paused_recording_draft.is_some(),
            )
            .finish()
    }
}

impl Default for LocalPasscodeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalPasscodeManager {
    /// Creates an unlocked passcode manager with no passcode configured.
    pub fn new() -> Self {
        Self {
            credential: None,
            locked: false,
            cooldown_until_ns: None,
            paused_recording_draft: None,
        }
    }

    /// Returns whether a local passcode is currently configured.
    pub const fn is_configured(&self) -> bool {
        self.credential.is_some()
    }

    /// Returns whether the client is currently behind the local passcode lock screen.
    pub const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Configures or replaces the local passcode using `Argon2id` and returns strength feedback.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Passcode`] if `passcode` is empty or `Argon2id` hashing fails.
    pub fn set_passcode(&mut self, passcode: &str) -> Result<PasscodeStrengthFeedback, CoreError> {
        if passcode.is_empty() {
            return Err(CoreError::Passcode("passcode cannot be empty".to_owned()));
        }
        let feedback = evaluate_passcode_strength(passcode);
        let salt = derive_salt();
        let digest = hash_with_argon2id(passcode.as_bytes(), &salt)?;
        self.credential = Some(PasscodeCredential { salt, digest });
        self.cooldown_until_ns = None;
        Ok(feedback)
    }

    /// Clears the local passcode and unlocks the session.
    pub fn clear_passcode(&mut self) {
        self.credential = None;
        self.locked = false;
        self.cooldown_until_ns = None;
    }

    /// Locks the application while preserving any active voice/round recording draft.
    pub fn lock(&mut self, paused_recording: Option<PausedRecordingDraft>) {
        if self.credential.is_some() {
            self.locked = true;
        }
        if paused_recording.is_some() {
            self.paused_recording_draft = paused_recording;
        }
    }

    /// Returns and clears the paused voice/round recording draft after unlocking.
    pub fn take_paused_recording(&mut self) -> Option<PausedRecordingDraft> {
        self.paused_recording_draft.take()
    }

    /// Peeks at the preserved voice/round recording draft while locked or unlocked.
    pub const fn paused_recording(&self) -> Option<&PausedRecordingDraft> {
        self.paused_recording_draft.as_ref()
    }

    /// Attempts to unlock with `attempt` at monotonic timestamp `now_mono_ns`.
    ///
    /// Enforces `WRONG_PASSCODE_COOLDOWN_NS` (`1500 ms`) on wrong attempts before checking again.
    pub fn verify_unlock(&mut self, attempt: &str, now_mono_ns: u64) -> UnlockOutcome {
        let Some(cred) = &self.credential else {
            self.locked = false;
            return UnlockOutcome::Unlocked;
        };

        if let Some(until) = self.cooldown_until_ns
            && now_mono_ns < until
        {
            let remaining_ms = (until - now_mono_ns).div_ceil(1_000_000).max(1);
            return UnlockOutcome::CooldownActive { remaining_ms };
        }

        let attempt_bytes = Zeroizing::new(attempt.as_bytes().to_vec());
        let matched = hash_with_argon2id(&attempt_bytes, &cred.salt)
            .is_ok_and(|computed| constant_time_eq_32(&computed, &cred.digest));

        if matched {
            self.locked = false;
            self.cooldown_until_ns = None;
            UnlockOutcome::Unlocked
        } else {
            self.cooldown_until_ns = Some(now_mono_ns.saturating_add(WRONG_PASSCODE_COOLDOWN_NS));
            UnlockOutcome::WrongPasscode {
                cooldown_ms: WRONG_PASSCODE_COOLDOWN_NS / 1_000_000,
            }
        }
    }
}

fn derive_salt() -> [u8; 16] {
    let seq = SALT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    let mut hasher = blake3::Hasher::new();
    hasher.update(&seq.to_le_bytes());
    hasher.update(&nanos.to_le_bytes());
    let hash = hasher.finalize();
    let mut salt = [0_u8; 16];
    salt.copy_from_slice(&hash.as_bytes()[..16]);
    salt
}

fn hash_with_argon2id(passcode: &[u8], salt: &[u8; 16]) -> Result<[u8; 32], CoreError> {
    let params = Params::new(4096, 2, 1, Some(32))
        .map_err(|err| CoreError::Passcode(format!("invalid argon2 params: {err}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0_u8; 32]);
    argon2
        .hash_password_into(passcode, salt, out.as_mut())
        .map_err(|err| CoreError::Passcode(format!("argon2 hash failed: {err}")))?;
    Ok(*out)
}

fn constant_time_eq_32(lhs: &[u8; 32], rhs: &[u8; 32]) -> bool {
    let mut diff = 0_u8;
    for (a, b) in lhs.iter().zip(rhs.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}
