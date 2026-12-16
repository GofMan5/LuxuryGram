//! Pure-Rust `Telegram Desktop` (`tdesktop`) `tdata` cryptography primitives.
//!
//! Matches `Telegram/SourceFiles/storage/details/storage_file_utilities.cpp` and
//! `Telegram/SourceFiles/mtproto/mtproto_auth_key.cpp`:
//! - `compute_data_name_key` + `to_file_part` (`"data"` -> `"D877F783D5D3EF8C"`)
//! - `create_local_key` (`SHA-512` + `PBKDF2-HMAC-SHA512`)
//! - `create_legacy_local_key` (`PBKDF2-HMAC-SHA1`)
//! - `prepare_aes_oldmtp` + `AES-256-IGE` + `prepare_encrypted` / `decrypt_local`

use aes::Aes256;
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use chacha20poly1305::Nonce;
use chacha20poly1305::aead::Generate;
use md5::Digest as _;
use pbkdf2::pbkdf2_hmac;
use sha1::{Digest as _, Sha1};
use sha2::Sha512;
use zeroize::{Zeroize, Zeroizing};

use crate::error::StorageError;

/// Length of a Telegram Desktop local or `MTProto` authorization key in bytes (`256`).
pub const TDATA_KEY_LEN: usize = 256;
/// Length of a Telegram Desktop local encryption salt in bytes (`32`).
pub const TDATA_SALT_LEN: usize = 32;

const STRONG_KDF_ITERATIONS: u32 = 100_000;
const LEGACY_PASSCODE_ITERATIONS: u32 = 4_000;
const LEGACY_EMPTY_ITERATIONS: u32 = 4;
const MAX_ENCRYPTED_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;
const AES_BLOCK_LEN: usize = 16;

/// Direction selector for `MTProto` 1.0 (`oldmtp`) AES key/IV derivation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AesDirection {
    /// Outgoing direction (`x = 0`).
    Send,
    /// Incoming / local `tdata` direction (`x = 8`).
    Receive,
}

/// Generates 32 cryptographically random bytes via the OS CSPRNG.
pub(crate) fn random_bytes_32() -> [u8; TDATA_SALT_LEN] {
    let mut out = [0_u8; TDATA_SALT_LEN];
    let n1 = Nonce::generate();
    let n2 = Nonce::generate();
    let n3 = Nonce::generate();
    out[..12].copy_from_slice(n1.as_slice());
    out[12..24].copy_from_slice(n2.as_slice());
    out[24..32].copy_from_slice(&n3.as_slice()[..8]);
    out
}

/// Computes Telegram Desktop's 64-bit `FileKey` for an account data name (`ComputeDataNameKey`).
///
/// For `"data"`, this returns `0xC8FE_3D5D_387F_778D`, which [`to_file_part`] formats as
/// `"D877F783D5D3EF8C"`.
pub fn compute_data_name_key(name: &str) -> u64 {
    let digest: [u8; 16] = md5::Md5::digest(name.as_bytes()).into();
    let first_eight = [
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ];
    u64::from_le_bytes(first_eight)
}

/// Formats a 64-bit `FileKey` into Telegram Desktop's 16-character low-nibble-first hex string (`ToFilePart`).
pub fn to_file_part(mut key: u64) -> String {
    let mut result = String::with_capacity(16);
    for _ in 0..16 {
        let nibble = u8::try_from(key & 0x0F).unwrap_or(0);
        let ch = if nibble < 0x0A {
            char::from(b'0' + nibble)
        } else {
            char::from(b'A' + (nibble - 0x0A))
        };
        result.push(ch);
        key >>= 4;
    }
    result
}

/// Derives a 256-byte local key using Telegram Desktop's modern `CreateLocalKey` KDF:
/// `PBKDF2-HMAC-SHA512(SHA512(salt || passcode || salt), salt, 1 or 100_000)`.
pub fn create_local_key(
    passcode: &[u8],
    salt: &[u8; TDATA_SALT_LEN],
) -> Zeroizing<[u8; TDATA_KEY_LEN]> {
    let mut prehash = Sha512::new();
    prehash.update(salt);
    prehash.update(passcode);
    prehash.update(salt);
    let mut hash = Zeroizing::new(<[u8; 64]>::from(prehash.finalize()));

    let iterations = if passcode.is_empty() {
        1
    } else {
        STRONG_KDF_ITERATIONS
    };
    let mut key = Zeroizing::new([0_u8; TDATA_KEY_LEN]);
    pbkdf2_hmac::<Sha512>(hash.as_slice(), salt, iterations, key.as_mut());
    hash.zeroize();
    key
}

/// Derives a 256-byte local key using Telegram Desktop's legacy `CreateLegacyLocalKey` KDF:
/// `PBKDF2-HMAC-SHA1(passcode, salt, 4 or 4_000)`.
pub fn create_legacy_local_key(
    passcode: &[u8],
    salt: &[u8; TDATA_SALT_LEN],
) -> Zeroizing<[u8; TDATA_KEY_LEN]> {
    let iterations = if passcode.is_empty() {
        LEGACY_EMPTY_ITERATIONS
    } else {
        LEGACY_PASSCODE_ITERATIONS
    };
    let mut key = Zeroizing::new([0_u8; TDATA_KEY_LEN]);
    pbkdf2_hmac::<Sha1>(passcode, salt, iterations, key.as_mut());
    key
}

/// Derives `(aes_key, aes_iv)` using `AuthKey::prepareAES_oldmtp`.
pub fn prepare_aes_oldmtp(
    auth_key: &[u8; TDATA_KEY_LEN],
    msg_key: &[u8; 16],
    direction: AesDirection,
) -> (Zeroizing<[u8; 32]>, Zeroizing<[u8; 32]>) {
    let x = match direction {
        AesDirection::Send => 0_usize,
        AesDirection::Receive => 8_usize,
    };

    let sha1_a = sha1_parts(&[msg_key, &auth_key[x..x + 32]]);
    let sha1_b = sha1_parts(&[
        &auth_key[32 + x..48 + x],
        msg_key,
        &auth_key[48 + x..64 + x],
    ]);
    let sha1_c = sha1_parts(&[&auth_key[64 + x..96 + x], msg_key]);
    let sha1_d = sha1_parts(&[msg_key, &auth_key[96 + x..128 + x]]);

    let mut aes_key = Zeroizing::new([0_u8; 32]);
    aes_key[0..8].copy_from_slice(&sha1_a[0..8]);
    aes_key[8..20].copy_from_slice(&sha1_b[8..20]);
    aes_key[20..32].copy_from_slice(&sha1_c[4..16]);

    let mut aes_iv = Zeroizing::new([0_u8; 32]);
    aes_iv[0..12].copy_from_slice(&sha1_a[8..20]);
    aes_iv[12..20].copy_from_slice(&sha1_b[0..8]);
    aes_iv[20..24].copy_from_slice(&sha1_c[16..20]);
    aes_iv[24..32].copy_from_slice(&sha1_d[0..8]);

    (aes_key, aes_iv)
}

/// Encrypts `plaintext` with `AES-256-IGE` (length must be a multiple of 16).
///
/// # Errors
///
/// Returns [`StorageError::Crypto`] if `plaintext.len()` is not a multiple of 16 bytes.
pub fn aes_ige_encrypt(
    plaintext: &[u8],
    key: &[u8; 32],
    iv: &[u8; 32],
) -> Result<Vec<u8>, StorageError> {
    if plaintext.len() % AES_BLOCK_LEN != 0 {
        return Err(StorageError::Crypto {
            reason: "AES-IGE plaintext length must be a multiple of 16 bytes",
        });
    }

    let cipher = Aes256::new(&Array::from(*key));
    let mut c_prev = copy_block(&iv[0..16]);
    let mut p_prev = copy_block(&iv[16..32]);
    let mut out = Vec::with_capacity(plaintext.len());

    for chunk in plaintext.chunks_exact(AES_BLOCK_LEN) {
        let plain = copy_block(chunk);
        let xored = xor_block(plain, c_prev);
        let mut block = Array::from(xored);
        cipher.encrypt_block(&mut block);
        let encrypted_raw: [u8; AES_BLOCK_LEN] = block.into();
        let cipher_block = xor_block(encrypted_raw, p_prev);
        out.extend_from_slice(&cipher_block);
        c_prev = cipher_block;
        p_prev = plain;
    }

    c_prev.zeroize();
    p_prev.zeroize();
    Ok(out)
}

/// Decrypts `ciphertext` with `AES-256-IGE` (length must be a multiple of 16).
///
/// # Errors
///
/// Returns [`StorageError::Crypto`] if `ciphertext.len()` is not a multiple of 16 bytes.
pub fn aes_ige_decrypt(
    ciphertext: &[u8],
    key: &[u8; 32],
    iv: &[u8; 32],
) -> Result<Vec<u8>, StorageError> {
    if ciphertext.len() % AES_BLOCK_LEN != 0 {
        return Err(StorageError::Crypto {
            reason: "AES-IGE ciphertext length must be a multiple of 16 bytes",
        });
    }

    let cipher = Aes256::new(&Array::from(*key));
    let mut c_prev = copy_block(&iv[0..16]);
    let mut p_prev = copy_block(&iv[16..32]);
    let mut out = Vec::with_capacity(ciphertext.len());

    for chunk in ciphertext.chunks_exact(AES_BLOCK_LEN) {
        let cipher_block = copy_block(chunk);
        let xored = xor_block(cipher_block, p_prev);
        let mut block = Array::from(xored);
        cipher.decrypt_block(&mut block);
        let decrypted_raw: [u8; AES_BLOCK_LEN] = block.into();
        let plain = xor_block(decrypted_raw, c_prev);
        out.extend_from_slice(&plain);
        c_prev = cipher_block;
        p_prev = plain;
    }

    c_prev.zeroize();
    p_prev.zeroize();
    Ok(out)
}

/// Encrypts `payload` using Telegram Desktop's `PrepareEncrypted` envelope:
/// `msg_key (16B SHA1) || AES-256-IGE(len_u32_le || payload || random_pad_to_16)`.
///
/// # Errors
///
/// Returns [`StorageError::Oversized`] if `payload` exceeds `64 MiB`.
pub fn prepare_encrypted(
    payload: &[u8],
    key: &[u8; TDATA_KEY_LEN],
) -> Result<Vec<u8>, StorageError> {
    let Some(data_len) = payload.len().checked_add(4) else {
        return Err(StorageError::Oversized {
            field: "tdata_encrypted",
            actual: u64::MAX,
            limit: u64::try_from(MAX_ENCRYPTED_PAYLOAD_BYTES).unwrap_or(u64::MAX),
        });
    };
    if data_len > MAX_ENCRYPTED_PAYLOAD_BYTES {
        return Err(StorageError::Oversized {
            field: "tdata_encrypted",
            actual: u64::try_from(data_len).unwrap_or(u64::MAX),
            limit: u64::try_from(MAX_ENCRYPTED_PAYLOAD_BYTES).unwrap_or(u64::MAX),
        });
    }

    let data_len_u32 = u32::try_from(data_len).map_err(|_| StorageError::Oversized {
        field: "tdata_encrypted",
        actual: u64::try_from(data_len).unwrap_or(u64::MAX),
        limit: u64::from(u32::MAX),
    })?;
    let rem = data_len % AES_BLOCK_LEN;
    let pad_len = if rem == 0 { 0 } else { AES_BLOCK_LEN - rem };
    let full_len = data_len + pad_len;

    let mut to_encrypt = Zeroizing::new(Vec::with_capacity(full_len));
    to_encrypt.extend_from_slice(&data_len_u32.to_le_bytes());
    to_encrypt.extend_from_slice(payload);
    if pad_len > 0 {
        let pad = random_bytes_32();
        to_encrypt.extend_from_slice(&pad[..pad_len]);
    }

    let digest = sha1_parts(&[to_encrypt.as_slice()]);
    let mut msg_key = [0_u8; 16];
    msg_key.copy_from_slice(&digest[..16]);

    let (aes_key, aes_iv) = prepare_aes_oldmtp(key, &msg_key, AesDirection::Receive);
    let ciphertext = aes_ige_encrypt(to_encrypt.as_slice(), &aes_key, &aes_iv)?;

    let mut out = Vec::with_capacity(16 + ciphertext.len());
    out.extend_from_slice(&msg_key);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts and authenticates a `PrepareEncrypted` blob (`DecryptLocal` parity).
///
/// # Errors
///
/// Returns [`StorageError::Crypto`] when ciphertext framing, SHA-1 `msg_key`
/// verification, or inner length bounds fail.
pub fn decrypt_local(encrypted: &[u8], key: &[u8; TDATA_KEY_LEN]) -> Result<Vec<u8>, StorageError> {
    if encrypted.len() <= 16
        || encrypted.len() % AES_BLOCK_LEN != 0
        || encrypted.len() > MAX_ENCRYPTED_PAYLOAD_BYTES
    {
        return Err(StorageError::Crypto {
            reason: "bad tdata encrypted block size",
        });
    }

    let mut msg_key = [0_u8; 16];
    msg_key.copy_from_slice(&encrypted[..16]);
    let ciphertext = &encrypted[16..];
    let full_len = ciphertext.len();

    let (aes_key, aes_iv) = prepare_aes_oldmtp(key, &msg_key, AesDirection::Receive);
    let decrypted = Zeroizing::new(aes_ige_decrypt(ciphertext, &aes_key, &aes_iv)?);

    let actual_sha1 = sha1_parts(&[decrypted.as_slice()]);
    if !constant_time_eq_16(&actual_sha1[..16], &msg_key) {
        return Err(StorageError::Crypto {
            reason: "tdata local decryption failed (wrong key or tampered blob)",
        });
    }

    let Some(len_bytes) = decrypted.get(..4) else {
        return Err(StorageError::Crypto {
            reason: "tdata decrypted block missing length prefix",
        });
    };
    let data_len_u32 = u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]);
    let data_len = usize::try_from(data_len_u32).unwrap_or(usize::MAX);
    if data_len < 4 || data_len > full_len || data_len <= full_len.saturating_sub(AES_BLOCK_LEN) {
        return Err(StorageError::Crypto {
            reason: "tdata decrypted inner length outside valid block range",
        });
    }

    Ok(decrypted[4..data_len].to_vec())
}

fn sha1_parts(parts: &[&[u8]]) -> [u8; 20] {
    let mut hasher = Sha1::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

fn copy_block(slice: &[u8]) -> [u8; AES_BLOCK_LEN] {
    let mut block = [0_u8; AES_BLOCK_LEN];
    block.copy_from_slice(&slice[..AES_BLOCK_LEN]);
    block
}

fn xor_block(a: [u8; AES_BLOCK_LEN], b: [u8; AES_BLOCK_LEN]) -> [u8; AES_BLOCK_LEN] {
    let mut out = [0_u8; AES_BLOCK_LEN];
    for i in 0..AES_BLOCK_LEN {
        out[i] = a[i] ^ b[i];
    }
    out
}

fn constant_time_eq_16(a: &[u8], b: &[u8; 16]) -> bool {
    if a.len() != 16 {
        return false;
    }
    let mut diff = 0_u8;
    for i in 0..16 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_name_key_and_file_part_match_tdesktop() {
        let key = compute_data_name_key("data");
        assert_eq!(to_file_part(key), "D877F783D5D3EF8C");

        let key2 = compute_data_name_key("data#2");
        assert_ne!(key2, key);
        assert_eq!(to_file_part(key2).len(), 16);
    }

    #[test]
    fn kdfs_derive_deterministic_256_byte_keys() {
        let salt = [0x5A_u8; TDATA_SALT_LEN];
        let k_empty = create_local_key(b"", &salt);
        let k_empty_again = create_local_key(b"", &salt);
        assert_eq!(&*k_empty, &*k_empty_again);

        let k_pass = create_local_key(b"passcode", &salt);
        assert_ne!(&*k_pass, &*k_empty);

        let legacy_empty = create_legacy_local_key(b"", &salt);
        let legacy_empty_again = create_legacy_local_key(b"", &salt);
        assert_eq!(&*legacy_empty, &*legacy_empty_again);
        assert_ne!(&*legacy_empty, &*k_empty);
    }

    #[test]
    fn aes_ige_and_prepare_encrypted_roundtrip_and_reject_tamper() {
        let salt = [0x13_u8; TDATA_SALT_LEN];
        let key = create_local_key(b"", &salt);
        let payload = b"luxurygram-tdata-binary-payload-v1";

        let mut encrypted = prepare_encrypted(payload, &key).expect("encrypt local");
        assert!(encrypted.len() > 16 && encrypted.len().is_multiple_of(16));

        let decrypted = decrypt_local(&encrypted, &key).expect("decrypt local");
        assert_eq!(decrypted, payload);

        let wrong_key = create_local_key(b"wrong", &[0x99_u8; TDATA_SALT_LEN]);
        assert!(decrypt_local(&encrypted, &wrong_key).is_err());

        let last_idx = encrypted.len() - 1;
        encrypted[last_idx] ^= 0xFF;
        assert!(decrypt_local(&encrypted, &key).is_err());
    }
}
