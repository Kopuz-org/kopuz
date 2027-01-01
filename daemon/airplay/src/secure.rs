//! HAP's encrypted framing for a TCP connection once pairing agreed on keys: blocks of at most
//! 1024 bytes, each a little-endian length, the ChaCha20-Poly1305 ciphertext and its tag, with
//! the length as associated data and a per-direction counter as the nonce.

use crate::crypto::{self, Key, TAG};

const BLOCK: usize = 1024;

pub(crate) struct Secure {
    out: Key,
    sent: u64,
    input: Key,
    received: u64,
    pending: Vec<u8>,
}

impl Secure {
    pub(crate) fn new(out: &[u8; 32], input: &[u8; 32]) -> Result<Self, String> {
        Ok(Self {
            out: Key::new(out)?,
            sent: 0,
            input: Key::new(input)?,
            received: 0,
            pending: Vec::new(),
        })
    }

    /// Both directions of a channel from a shared secret, named by its salt and the info
    /// strings for what this side writes and reads.
    pub(crate) fn derived(
        secret: &[u8],
        salt: &str,
        write: &str,
        read: &str,
    ) -> Result<Self, String> {
        Self::new(
            &crypto::derive(salt, write, secret),
            &crypto::derive(salt, read, secret),
        )
    }

    pub(crate) fn seal(&mut self, plain: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(plain.len() + plain.len().div_ceil(BLOCK) * (2 + TAG));
        for block in plain.chunks(BLOCK) {
            let length = (block.len() as u16).to_le_bytes();
            out.extend_from_slice(&length);
            out.extend(self.out.seal(crypto::counter(self.sent), &length, block));
            self.sent += 1;
        }
        out
    }

    /// The plaintext of every block `data` completes; a partial block waits for the rest.
    pub(crate) fn open(&mut self, data: &[u8]) -> Result<Vec<u8>, String> {
        self.pending.extend_from_slice(data);
        let mut plain = Vec::new();
        let mut used = 0;
        while let Some(header) = self.pending.get(used..used + 2) {
            let length = [header[0], header[1]];
            let size = usize::from(u16::from_le_bytes(length));
            if size > BLOCK {
                return Err(format!("an encrypted block claims {size} bytes"));
            }
            let Some(block) = self.pending.get(used + 2..used + 2 + size + TAG) else {
                break;
            };
            plain.extend(
                self.input
                    .open(crypto::counter(self.received), &length, block)?,
            );
            self.received += 1;
            used += 2 + size + TAG;
        }
        self.pending.drain(..used);
        Ok(plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Secure, Secure) {
        let (a, b) = ([1u8; 32], [2u8; 32]);
        (Secure::new(&a, &b).unwrap(), Secure::new(&b, &a).unwrap())
    }

    #[test]
    fn a_long_message_goes_out_in_blocks_and_comes_back_whole() {
        let (mut sender, mut receiver) = pair();
        let message: Vec<u8> = (0..2500u32).map(|i| i as u8).collect();
        let sealed = sender.seal(&message);
        assert_eq!(sealed.len(), 2500 + 3 * (2 + TAG));
        assert_eq!(&sealed[..2], &1024u16.to_le_bytes());
        assert_eq!(receiver.open(&sealed).unwrap(), message);
    }

    #[test]
    fn blocks_split_across_reads_are_held_until_complete() {
        let (mut sender, mut receiver) = pair();
        let sealed = [sender.seal(b"first"), sender.seal(b"second")].concat();
        let (head, tail) = sealed.split_at(9);
        assert_eq!(receiver.open(head).unwrap(), b"");
        assert_eq!(receiver.open(tail).unwrap(), b"firstsecond");
    }

    #[test]
    fn the_counter_runs_per_direction() {
        let (mut sender, mut receiver) = pair();
        let first = sender.seal(b"x");
        let second = sender.seal(b"x");
        assert_ne!(first, second);
        assert!(
            receiver.open(&second).is_err(),
            "a block out of order fails"
        );
    }
}
