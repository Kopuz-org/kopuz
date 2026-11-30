//! Shared AEAD encryption helpers for Kopuzer hub payloads (remote control
//! envelopes, playback state updates, and E2EE sync operations).
//!
//! Uses AES-256-GCM with random 96-bit nonces and domain-separated 256-bit keys
//! derived via SHA-256 so the hub server and Redis pub/sub only ever relay
//! opaque ciphertexts.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use api::ApiError;
use rand::RngExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

pub(crate) const NONCE_LEN: usize = 12;

/// Derive a 256-bit domain-separated AEAD key from account key material.
pub(crate) fn derive_domain_key(secret_material: &str, domain: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"kopuzer-e2ee-v1\0");
    hasher.update(domain.as_bytes());
    hasher.update(b"\0");
    hasher.update(secret_material.as_bytes());
    hasher.finalize().into()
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
        let key = derive_domain_key("user-123", "remote-cmd");
        let other_key = derive_domain_key("user-456", "remote-cmd");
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
}
