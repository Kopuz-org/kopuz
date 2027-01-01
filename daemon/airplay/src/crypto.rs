//! The primitives HAP builds on, over `ring`: HKDF-SHA-512 key derivation and
//! ChaCha20-Poly1305 with HAP's nonce layout.

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf;
use ring::rand::{SecureRandom as _, SystemRandom};

pub(crate) const TAG: usize = 16;

struct Length(usize);

impl hkdf::KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

/// A 32-byte key derived from `secret` with HKDF-SHA-512, named by its salt and info strings.
pub(crate) fn derive(salt: &str, info: &str, secret: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    let filled = hkdf::Salt::new(hkdf::HKDF_SHA512, salt.as_bytes())
        .extract(secret)
        .expand(&[info.as_bytes()], Length(key.len()))
        .and_then(|okm| okm.fill(&mut key));
    // `expand` only refuses lengths over 255 hash blocks.
    debug_assert!(filled.is_ok());
    key
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "the system has no randomness to give".to_string())?;
    Ok(bytes)
}

/// HAP's 12-byte nonce: four zero bytes, then eight bytes that are either a little-endian
/// counter or a fixed label such as `PS-Msg05`.
pub(crate) fn nonce(tail: [u8; 8]) -> Nonce {
    let mut bytes = [0u8; 12];
    bytes[4..].copy_from_slice(&tail);
    Nonce::assume_unique_for_key(bytes)
}

pub(crate) fn label(label: &[u8; 8]) -> Nonce {
    nonce(*label)
}

pub(crate) fn counter(count: u64) -> Nonce {
    nonce(count.to_le_bytes())
}

pub(crate) struct Key(LessSafeKey);

impl Key {
    pub(crate) fn new(key: &[u8]) -> Result<Self, String> {
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, key)
            .map_err(|_| format!("a {}-byte key is not a ChaCha20 key", key.len()))?;
        Ok(Self(LessSafeKey::new(unbound)))
    }

    /// `plain` encrypted, with the tag appended.
    pub(crate) fn seal(&self, nonce: Nonce, aad: &[u8], plain: &[u8]) -> Vec<u8> {
        let mut sealed = Vec::with_capacity(plain.len() + TAG);
        sealed.extend_from_slice(plain);
        // Only fails for messages longer than ChaCha20's 256 GiB block counter.
        let _ = self
            .0
            .seal_in_place_append_tag(nonce, Aad::from(aad), &mut sealed);
        sealed
    }

    pub(crate) fn open(&self, nonce: Nonce, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, String> {
        let mut buffer = sealed.to_vec();
        let plain = self
            .0
            .open_in_place(nonce, Aad::from(aad), &mut buffer)
            .map_err(|_| "a message failed authentication".to_string())?;
        let length = plain.len();
        buffer.truncate(length);
        Ok(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_message_opens_with_the_same_nonce_and_aad_only() {
        let key = Key::new(&[7; 32]).unwrap();
        let sealed = key.seal(counter(3), b"aad", b"hello");
        assert_eq!(sealed.len(), 5 + TAG);
        assert_eq!(key.open(counter(3), b"aad", &sealed).unwrap(), b"hello");
        assert!(key.open(counter(4), b"aad", &sealed).is_err());
        assert!(key.open(counter(3), b"other", &sealed).is_err());
    }

    #[test]
    fn derived_keys_depend_on_salt_and_info() {
        let a = derive("Control-Salt", "Control-Write-Encryption-Key", b"secret");
        let b = derive("Control-Salt", "Control-Read-Encryption-Key", b"secret");
        let c = derive("Events-Salt", "Control-Write-Encryption-Key", b"secret");
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_eq!(
            a,
            derive("Control-Salt", "Control-Write-Encryption-Key", b"secret")
        );
    }
}
