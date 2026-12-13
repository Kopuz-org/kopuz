//! Shared AEAD encryption helpers for Kopuzer hub payloads (remote control
//! envelopes, playback state updates, and E2EE sync operations).
//!
//! Uses AES-256-GCM with random 96-bit nonces and domain-separated 256-bit keys
//! derived via SHA-256 from a random account key that only the user's devices
//! hold, so the hub server and Redis pub/sub only ever relay opaque ciphertexts.
//! The account key moves between devices as a recovery code the user types in.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use api::ApiError;
use rand::RngExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

pub(crate) const NONCE_LEN: usize = 12;
pub(crate) const ACCOUNT_KEY_LEN: usize = 32;
const RECOVERY_CHECKSUM_LEN: usize = 2;
const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Derive a 256-bit domain-separated AEAD key from the account key. The input
/// is already uniformly random, so a single hash is a sound KDF here.
pub(crate) fn derive_domain_key(account_key: &[u8; ACCOUNT_KEY_LEN], domain: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"kopuzer-e2ee-v2\0");
    hasher.update(domain.as_bytes());
    hasher.update(b"\0");
    hasher.update(account_key);
    hasher.finalize().into()
}

pub(crate) fn generate_account_key() -> [u8; ACCOUNT_KEY_LEN] {
    let mut key = [0u8; ACCOUNT_KEY_LEN];
    rand::rng().fill(&mut key);
    key
}

fn recovery_checksum(key: &[u8; ACCOUNT_KEY_LEN]) -> [u8; RECOVERY_CHECKSUM_LEN] {
    let digest = Sha256::new()
        .chain_update(b"kopuzer-recovery-v1\0")
        .chain_update(key)
        .finalize();
    [digest[0], digest[1]]
}

/// A short, non-secret tag the user compares across devices to see that they
/// hold the same key.
pub(crate) fn account_key_fingerprint(key: &[u8; ACCOUNT_KEY_LEN]) -> String {
    let digest = Sha256::new()
        .chain_update(b"kopuzer-fingerprint-v1\0")
        .chain_update(key)
        .finalize();
    let hex: String = digest[..4].iter().map(|b| format!("{b:02X}")).collect();
    format!("{}-{}", &hex[..4], &hex[4..])
}

/// The key plus a checksum, in base32 groups of four so it survives being read
/// aloud or typed on a phone.
pub(crate) fn encode_recovery_code(key: &[u8; ACCOUNT_KEY_LEN]) -> String {
    let mut bytes = key.to_vec();
    bytes.extend_from_slice(&recovery_checksum(key));
    let mut symbols = String::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            symbols.push(BASE32_ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        symbols.push(BASE32_ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    symbols
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

/// Accepts the code with any case, spacing or dashes; a typo fails the checksum.
pub(crate) fn decode_recovery_code(code: &str) -> Result<[u8; ACCOUNT_KEY_LEN], ApiError> {
    let invalid = || ApiError::invalid_input("that recovery code is not valid");
    let mut bytes = Vec::with_capacity(ACCOUNT_KEY_LEN + RECOVERY_CHECKSUM_LEN);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for ch in code.chars().filter(|c| c.is_ascii_alphanumeric()) {
        let upper = ch.to_ascii_uppercase() as u8;
        let value = BASE32_ALPHABET
            .iter()
            .position(|&symbol| symbol == upper)
            .ok_or_else(invalid)? as u32;
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    if bytes.len() != ACCOUNT_KEY_LEN + RECOVERY_CHECKSUM_LEN {
        return Err(invalid());
    }
    let mut key = [0u8; ACCOUNT_KEY_LEN];
    key.copy_from_slice(&bytes[..ACCOUNT_KEY_LEN]);
    if bytes[ACCOUNT_KEY_LEN..] != recovery_checksum(&key) {
        return Err(invalid());
    }
    Ok(key)
}

pub(crate) fn encrypt_bytes(
    key: &[u8; 32],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), ApiError> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rng().fill(&mut nonce_bytes);
    let key = Key::<Aes256Gcm>::from(*key);
    let cipher = Aes256Gcm::new(&key);
    let nonce = Nonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| ApiError::internal("failed to encrypt hub payload"))?;
    Ok((ciphertext, nonce_bytes.to_vec()))
}

pub(crate) fn decrypt_bytes(
    key: &[u8; 32],
    aad: &[u8],
    ciphertext: &[u8],
    nonce: &[u8],
) -> Result<Vec<u8>, ApiError> {
    let nonce = Nonce::try_from(nonce)
        .map_err(|_| ApiError::invalid_input("invalid hub encryption nonce length"))?;
    let key = Key::<Aes256Gcm>::from(*key);
    let cipher = Aes256Gcm::new(&key);
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| ApiError::invalid_input("failed to decrypt hub payload"))
}

pub(crate) fn encrypt_json<T: Serialize>(
    key: &[u8; 32],
    aad: &[u8],
    value: &T,
) -> Result<(Vec<u8>, Vec<u8>), ApiError> {
    let plaintext = serde_json::to_vec(value)
        .map_err(|error| ApiError::internal(format!("serializing hub payload: {error}")))?;
    encrypt_bytes(key, aad, &plaintext)
}

pub(crate) fn decrypt_json<T: DeserializeOwned>(
    key: &[u8; 32],
    aad: &[u8],
    ciphertext: &[u8],
    nonce: &[u8],
) -> Result<T, ApiError> {
    let plaintext = decrypt_bytes(key, aad, ciphertext, nonce)?;
    serde_json::from_slice(&plaintext)
        .map_err(|error| ApiError::invalid_input(format!("decoding hub payload: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Sample {
        cmd: String,
        position_ms: u64,
    }

    #[test]
    fn round_trip_and_authentication_checks() {
        let key = derive_domain_key(&[1u8; ACCOUNT_KEY_LEN], "remote-cmd");
        let other_key = derive_domain_key(&[2u8; ACCOUNT_KEY_LEN], "remote-cmd");
        assert_ne!(
            key,
            derive_domain_key(&[1u8; ACCOUNT_KEY_LEN], "remote-state")
        );
        let aad = b"user-123:remote";
        let payload = Sample {
            cmd: "seek".into(),
            position_ms: 42_000,
        };

        let (ct, nonce) = encrypt_json(&key, aad, &payload).expect("encrypt");
        assert_eq!(nonce.len(), NONCE_LEN);
        assert_ne!(ct, serde_json::to_vec(&payload).unwrap());

        let decoded: Sample = decrypt_json(&key, aad, &ct, &nonce).expect("decrypt");
        assert_eq!(decoded, payload);

        // Wrong key, wrong AAD, tampered ciphertext, or bad nonce must fail.
        assert!(decrypt_json::<Sample>(&other_key, aad, &ct, &nonce).is_err());
        assert!(decrypt_json::<Sample>(&key, b"other-aad", &ct, &nonce).is_err());
        let mut tampered = ct.clone();
        tampered[0] ^= 0xff;
        assert!(decrypt_json::<Sample>(&key, aad, &tampered, &nonce).is_err());
        assert!(decrypt_json::<Sample>(&key, aad, &ct, &[0u8; 4]).is_err());
    }

    #[test]
    fn recovery_code_round_trips_and_rejects_typos() {
        let key = generate_account_key();
        let code = encode_recovery_code(&key);
        assert_eq!(decode_recovery_code(&code).expect("decode"), key);

        let sloppy = code.to_lowercase().replace('-', " ");
        assert_eq!(decode_recovery_code(&sloppy).expect("decode sloppy"), key);

        let mut typo: Vec<char> = code.chars().collect();
        typo[0] = if typo[0] == 'A' { 'B' } else { 'A' };
        let typo: String = typo.into_iter().collect();
        assert!(decode_recovery_code(&typo).is_err());
        assert!(decode_recovery_code("").is_err());
        assert!(decode_recovery_code(&code[..code.len() - 5]).is_err());

        assert_eq!(account_key_fingerprint(&key).len(), 9);
        assert_ne!(
            account_key_fingerprint(&key),
            account_key_fingerprint(&generate_account_key())
        );
    }
}
