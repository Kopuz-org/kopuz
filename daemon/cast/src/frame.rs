//! CASTV2 framing: every message is a `CastMessage` protobuf behind its length as a big-endian u32.

use prost::Message as _;

/// The receiver refuses larger messages, so a longer length means the stream is out of step.
const MAX_FRAME: usize = 64 * 1024;

/// `cast_channel.proto`'s `CastMessage`.
#[derive(Clone, PartialEq, prost::Message)]
pub(crate) struct CastMessage {
    #[prost(enumeration = "ProtocolVersion", required, tag = "1")]
    pub protocol_version: i32,
    #[prost(string, required, tag = "2")]
    pub source_id: String,
    #[prost(string, required, tag = "3")]
    pub destination_id: String,
    #[prost(string, required, tag = "4")]
    pub namespace: String,
    #[prost(enumeration = "PayloadType", required, tag = "5")]
    pub payload_type: i32,
    #[prost(string, optional, tag = "6")]
    pub payload_utf8: Option<String>,
    /// Device authentication is the only binary namespace.
    #[prost(bytes = "vec", optional, tag = "7")]
    pub payload_binary: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub(crate) enum ProtocolVersion {
    Castv210 = 0,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub(crate) enum PayloadType {
    String = 0,
    Binary = 1,
}

impl CastMessage {
    pub(crate) fn text(source: &str, destination: &str, namespace: &str, payload: String) -> Self {
        Self {
            protocol_version: ProtocolVersion::Castv210 as i32,
            source_id: source.to_string(),
            destination_id: destination.to_string(),
            namespace: namespace.to_string(),
            payload_type: PayloadType::String as i32,
            payload_utf8: Some(payload),
            payload_binary: None,
        }
    }

    pub(crate) fn binary(
        source: &str,
        destination: &str,
        namespace: &str,
        payload: Vec<u8>,
    ) -> Self {
        Self {
            protocol_version: ProtocolVersion::Castv210 as i32,
            source_id: source.to_string(),
            destination_id: destination.to_string(),
            namespace: namespace.to_string(),
            payload_type: PayloadType::Binary as i32,
            payload_utf8: None,
            payload_binary: Some(payload),
        }
    }
}

pub(crate) fn encode(message: &CastMessage) -> Vec<u8> {
    let body = message.encode_to_vec();
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    frame
}

/// Reassembles messages from whatever the TLS stream hands over.
#[derive(Default)]
pub(crate) struct Frames {
    buffer: Vec<u8>,
}

impl Frames {
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The next whole message, once all of it has arrived.
    pub(crate) fn next_message(&mut self) -> Result<Option<CastMessage>, String> {
        let [a, b, c, d, ..] = self.buffer[..] else {
            return Ok(None);
        };
        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        if length > MAX_FRAME {
            return Err(format!(
                "a {length} byte message is longer than Cast allows"
            ));
        }
        let Some(body) = self.buffer.get(4..4 + length) else {
            return Ok(None);
        };
        let message =
            CastMessage::decode(body).map_err(|error| format!("unreadable message: {error}"))?;
        self.buffer.drain(..4 + length);
        Ok(Some(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ping() -> CastMessage {
        CastMessage::text(
            "sender-0",
            "receiver-0",
            "urn:x-cast:com.google.cast.tp.heartbeat",
            r#"{"type":"PING"}"#.to_string(),
        )
    }

    #[test]
    fn a_frame_is_its_length_then_the_message() {
        let frame = encode(&ping());
        let length = u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
        assert_eq!(length, frame.len() - 4);
        assert_eq!(CastMessage::decode(&frame[4..]).unwrap(), ping());
    }

    #[test]
    fn zero_valued_required_fields_still_go_on_the_wire() {
        let frame = encode(&ping());
        // Field 1 (varint) = 0 and field 5 (varint) = 0, which proto3 would leave out.
        assert_eq!(&frame[4..6], &[0x08, 0x00]);
        assert!(frame.windows(2).any(|pair| pair == [0x28, 0x00]));
    }

    #[test]
    fn messages_split_and_joined_across_reads_come_out_whole() {
        let mut bytes = encode(&ping());
        bytes.extend(encode(&CastMessage::text("a", "b", "c", "{}".to_string())));
        let mut frames = Frames::default();
        frames.push(&bytes[..3]);
        assert_eq!(frames.next_message().unwrap(), None);
        frames.push(&bytes[3..10]);
        assert_eq!(frames.next_message().unwrap(), None);
        frames.push(&bytes[10..]);
        assert_eq!(frames.next_message().unwrap(), Some(ping()));
        assert_eq!(frames.next_message().unwrap().unwrap().namespace, "c");
        assert_eq!(frames.next_message().unwrap(), None);
    }

    #[test]
    fn an_oversized_length_is_refused() {
        let mut frames = Frames::default();
        frames.push(&(1u32 << 20).to_be_bytes());
        assert!(frames.next_message().is_err());
    }
}
