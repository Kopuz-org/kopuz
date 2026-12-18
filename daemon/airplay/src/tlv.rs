//! TLV8, the type-length-value encoding HAP pairing messages use.

use crate::REFUSED;

pub(crate) const METHOD: u8 = 0x00;
pub(crate) const IDENTIFIER: u8 = 0x01;
pub(crate) const SALT: u8 = 0x02;
pub(crate) const PUBLIC_KEY: u8 = 0x03;
pub(crate) const PROOF: u8 = 0x04;
pub(crate) const ENCRYPTED_DATA: u8 = 0x05;
pub(crate) const STATE: u8 = 0x06;
pub(crate) const ERROR: u8 = 0x07;
pub(crate) const SIGNATURE: u8 = 0x0A;
pub(crate) const FLAGS: u8 = 0x13;

/// The `FLAGS` value asking for a pairing that is used once and never stored.
pub(crate) const TRANSIENT: u8 = 0x10;

/// Each item in order. A value longer than 255 bytes goes out as consecutive items of one type.
pub(crate) fn encode(items: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (kind, value) in items {
        if value.is_empty() {
            out.extend([*kind, 0]);
        }
        for chunk in value.chunks(255) {
            out.push(*kind);
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
    }
    out
}

/// A decoded message: consecutive items of one type are joined back into one value.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Items(Vec<(u8, Vec<u8>)>);

impl Items {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut items: Vec<(u8, Vec<u8>)> = Vec::new();
        let mut rest = bytes;
        let mut previous = None;
        while !rest.is_empty() {
            let [kind, length, tail @ ..] = rest else {
                return Err("a TLV item is cut short".to_string());
            };
            let length = usize::from(*length);
            let value = tail
                .get(..length)
                .ok_or_else(|| "a TLV value is cut short".to_string())?;
            match items.last_mut() {
                Some((last, joined)) if previous == Some(*kind) && *last == *kind => {
                    joined.extend_from_slice(value)
                }
                _ => items.push((*kind, value.to_vec())),
            }
            previous = Some(*kind);
            rest = &tail[length..];
        }
        Ok(Self(items))
    }

    pub(crate) fn get(&self, kind: u8) -> Option<&[u8]> {
        self.0
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, value)| value.as_slice())
    }

    /// The value of `kind`, or an error naming what was missing in which message.
    pub(crate) fn require(&self, kind: u8, message: &str) -> Result<&[u8], String> {
        self.get(kind)
            .ok_or_else(|| format!("{message} has no item {kind:#04x}"))
    }

    /// Fails with the receiver's own error code if it sent one.
    pub(crate) fn check(&self, message: &str) -> Result<(), String> {
        match self.get(ERROR) {
            Some([2]) => Err(format!("{message}: {REFUSED}")),
            Some([3]) => Err(format!(
                "{message}: the receiver asks to wait before pairing again"
            )),
            Some([6]) => Err(format!("{message}: the receiver is not accepting pairings")),
            Some([7]) => Err(format!(
                "{message}: the receiver is pairing with someone else"
            )),
            Some(code) => Err(format!("{message}: the receiver answered error {code:?}")),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_round_trip_in_order() {
        let bytes = encode(&[(STATE, &[1]), (METHOD, &[0]), (FLAGS, &[TRANSIENT])]);
        assert_eq!(bytes, [6, 1, 1, 0, 1, 0, 0x13, 1, 0x10]);
        let items = Items::decode(&bytes).unwrap();
        assert_eq!(items.get(STATE), Some(&[1][..]));
        assert_eq!(items.get(FLAGS), Some(&[TRANSIENT][..]));
        assert_eq!(items.get(SALT), None);
    }

    #[test]
    fn a_long_value_is_split_and_joined_again() {
        let key: Vec<u8> = (0..384u32).map(|i| i as u8).collect();
        let bytes = encode(&[(PUBLIC_KEY, &key), (PROOF, &[9; 3])]);
        assert_eq!(&bytes[..2], [PUBLIC_KEY, 255]);
        assert_eq!(&bytes[257..259], [PUBLIC_KEY, 129]);
        let items = Items::decode(&bytes).unwrap();
        assert_eq!(items.get(PUBLIC_KEY), Some(key.as_slice()));
        assert_eq!(items.get(PROOF), Some(&[9; 3][..]));
    }

    #[test]
    fn an_empty_value_is_kept() {
        let bytes = encode(&[(IDENTIFIER, &[])]);
        assert_eq!(bytes, [IDENTIFIER, 0]);
        assert_eq!(
            Items::decode(&bytes).unwrap().get(IDENTIFIER),
            Some(&[][..])
        );
    }

    #[test]
    fn a_truncated_message_is_an_error() {
        assert!(Items::decode(&[PUBLIC_KEY]).is_err());
        assert!(Items::decode(&[PUBLIC_KEY, 4, 1, 2]).is_err());
    }

    #[test]
    fn the_receivers_error_is_reported() {
        let items = Items::decode(&encode(&[(STATE, &[4]), (ERROR, &[2])])).unwrap();
        let error = items.check("pair-setup M4").unwrap_err();
        assert!(crate::refused(&error), "{error}");
        assert!(
            Items::decode(&encode(&[(STATE, &[2])]))
                .unwrap()
                .check("x")
                .is_ok()
        );
    }
}
