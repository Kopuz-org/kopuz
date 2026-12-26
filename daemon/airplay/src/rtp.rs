//! The UDP side of a realtime AirPlay 2 stream: ALAC frames in encrypted RTP packets, the
//! sync packets that tie RTP time to the NTP clock, answers to the receiver's NTP timing
//! requests, and resends of packets it reports lost.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::crypto::{self, Key};

pub(crate) const RATE: u32 = 44_100;
pub(crate) const CHANNELS: usize = 2;
/// Frames in one packet, the `spf` agreed in SETUP.
pub(crate) const FRAMES: usize = 352;

/// One ALAC frame holding `samples` (interleaved stereo, `FRAMES` frames) uncompressed: the
/// "escape" form every ALAC decoder reads, so no encoder is needed.
pub(crate) fn alac(samples: &[i16]) -> Vec<u8> {
    let capacity = (23 + samples.len() * 16 + 3).div_ceil(8);
    let mut bits = Bits::with_capacity(capacity);
    // A channel pair element, instance 0, 12 unused bits, no sample count (a full frame),
    // nothing shifted, uncompressed.
    bits.push(1, 3);
    bits.push(0, 4);
    bits.push(0, 12);
    bits.push(0, 1);
    bits.push(0, 2);
    bits.push(1, 1);
    for sample in samples {
        bits.push(u32::from(*sample as u16), 16);
    }
    // The end element.
    bits.push(7, 3);
    bits.bytes
}

struct Bits {
    bytes: Vec<u8>,
    used: u32,
}

impl Bits {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(capacity),
            used: 0,
        }
    }

    /// The low `count` bits of `value`, most significant first.
    fn push(&mut self, value: u32, count: u32) {
        for bit in (0..count).rev() {
            if self.used.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if (value >> bit) & 1 == 1
                && let Some(last) = self.bytes.last_mut()
            {
                *last |= 0x80 >> (self.used % 8);
            }
            self.used += 1;
        }
    }
}

/// An RTP audio packet: the 12-byte header, the payload sealed with the stream key (the
/// header's timestamp and SSRC as associated data), then the nonce's eight counter bytes.
pub(crate) fn audio_packet(
    key: &Key,
    nonce: u64,
    first: bool,
    sequence: u16,
    timestamp: u32,
    ssrc: u32,
    payload: &[u8],
) -> Vec<u8> {
    let mut packet = Vec::with_capacity(12 + payload.len() + crypto::TAG + 8);
    packet.push(0x80);
    packet.push(if first { 0xE0 } else { 0x60 });
    packet.extend(sequence.to_be_bytes());
    packet.extend(timestamp.to_be_bytes());
    packet.extend(ssrc.to_be_bytes());
    let sealed = key.seal(crypto::counter(nonce), &packet[4..12], payload);
    packet.extend(sealed);
    packet.extend(nonce.to_le_bytes());
    packet
}

/// Tells the receiver that frame `timestamp - latency` plays at `ntp`, and that `timestamp`
/// is the newest frame sent.
pub(crate) fn sync_packet(first: bool, timestamp: u32, latency: u32, ntp: u64) -> [u8; 20] {
    let mut packet = [0u8; 20];
    packet[0] = if first { 0x90 } else { 0x80 };
    packet[1] = 0xD4;
    packet[2..4].copy_from_slice(&7u16.to_be_bytes());
    packet[4..8].copy_from_slice(&timestamp.wrapping_sub(latency).to_be_bytes());
    packet[8..16].copy_from_slice(&ntp.to_be_bytes());
    packet[16..20].copy_from_slice(&timestamp.to_be_bytes());
    packet
}

/// The answer to an NTP timing request (`0x52`): its send time echoed as the reference,
/// and `now` as both the receive and the send time.
pub(crate) fn timing_reply(request: &[u8], now: u64) -> Option<[u8; 32]> {
    if request.len() < 32 || request[1] & 0x7F != 0x52 {
        return None;
    }
    let mut reply = [0u8; 32];
    reply[0] = request[0];
    reply[1] = 0xD3;
    reply[2..4].copy_from_slice(&7u16.to_be_bytes());
    reply[8..16].copy_from_slice(&request[24..32]);
    reply[16..24].copy_from_slice(&now.to_be_bytes());
    reply[24..32].copy_from_slice(&now.to_be_bytes());
    Some(reply)
}

/// The first sequence number and count of packets a retransmit request (`0x55`) asks for.
pub(crate) fn retransmit_request(request: &[u8]) -> Option<(u16, u16)> {
    if request.len() < 8 || request[1] & 0x7F != 0x55 {
        return None;
    }
    Some((
        u16::from_be_bytes([request[4], request[5]]),
        u16::from_be_bytes([request[6], request[7]]),
    ))
}

/// A sent packet wrapped to go out again on the control port.
pub(crate) fn resend(packet: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + packet.len());
    out.extend([0x80, 0xD6]);
    out.extend(packet.get(2..4).unwrap_or(&[0, 0]));
    out.extend_from_slice(packet);
    out
}

/// Seconds between the NTP epoch (1900) and the Unix one.
const NTP_UNIX: u64 = 0x83AA_7E80;

/// A 64-bit NTP time that never steps: the wall clock read once, then advanced by the
/// monotonic one, so timing answers and sync packets agree with each other.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Clock {
    origin: Instant,
    ntp: u64,
}

impl Clock {
    pub(crate) fn new() -> Self {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self {
            origin: Instant::now(),
            ntp: ntp(since + Duration::from_secs(NTP_UNIX)),
        }
    }

    pub(crate) fn at(&self, instant: Instant) -> u64 {
        self.ntp
            .wrapping_add(ntp(instant.saturating_duration_since(self.origin)))
    }

    pub(crate) fn now(&self) -> u64 {
        self.at(Instant::now())
    }
}

fn ntp(duration: Duration) -> u64 {
    let fraction = (u64::from(duration.subsec_nanos()) << 32) / 1_000_000_000;
    (duration.as_secs() << 32) | fraction
}

/// Packets kept for resending, by sequence number.
pub(crate) struct Backlog {
    slots: Vec<Option<(u16, Vec<u8>)>>,
}

impl Backlog {
    pub(crate) fn new(size: usize) -> Self {
        Self {
            slots: vec![None; size],
        }
    }

    pub(crate) fn keep(&mut self, sequence: u16, packet: Vec<u8>) {
        let slot = usize::from(sequence) % self.slots.len();
        self.slots[slot] = Some((sequence, packet));
    }

    pub(crate) fn get(&self, sequence: u16) -> Option<&[u8]> {
        match &self.slots[usize::from(sequence) % self.slots.len()] {
            Some((kept, packet)) if *kept == sequence => Some(packet),
            _ => None,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Reads an escape ALAC frame back into its samples, as a decoder does.
    pub(crate) fn unalac(frame: &[u8]) -> Option<Vec<i16>> {
        let bit = |at: usize| (frame[at / 8] >> (7 - at % 8)) & 1;
        let read = |at: usize, count: usize| {
            (0..count).fold(0u32, |value, i| value << 1 | u32::from(bit(at + i)))
        };
        if read(0, 3) != 1 || read(19, 1) != 0 || read(22, 1) != 1 {
            return None;
        }
        let samples = FRAMES * CHANNELS;
        let decoded = (0..samples)
            .map(|i| read(23 + i * 16, 16) as u16 as i16)
            .collect();
        (read(23 + samples * 16, 3) == 7).then_some(decoded)
    }

    #[test]
    fn an_escape_frame_holds_every_sample_and_ends() {
        let samples: Vec<i16> = (0..FRAMES * CHANNELS)
            .map(|i| (i as i16).wrapping_mul(97).wrapping_sub(12_000))
            .collect();
        let frame = alac(&samples);
        // 23 header bits, 16 per sample, 3 for the end element, rounded up to whole bytes.
        assert_eq!(frame.len(), (23 + samples.len() * 16 + 3).div_ceil(8));
        assert_eq!(
            [frame[0], frame[1], frame[2] & 0xFE],
            [0x20, 0x00, 0x02],
            "stereo, full frame, uncompressed"
        );
        assert_eq!(unalac(&frame), Some(samples));
    }

    #[test]
    fn an_audio_packet_opens_with_the_stream_key() {
        let key = Key::new(&[9; 32]).unwrap();
        let payload = alac(&[0; FRAMES * CHANNELS]);
        let packet = audio_packet(&key, 5, true, 0xBEEF, 0x01020304, 0xCAFE, &payload);
        assert_eq!(
            &packet[..12],
            [0x80, 0xE0, 0xBE, 0xEF, 1, 2, 3, 4, 0, 0, 0xCA, 0xFE]
        );
        let (sealed, nonce) = packet[12..].split_at(packet.len() - 12 - 8);
        assert_eq!(nonce, 5u64.to_le_bytes());
        let opened = key
            .open(crypto::counter(5), &packet[4..12], sealed)
            .unwrap();
        assert_eq!(opened, payload);
        assert!(
            key.open(crypto::counter(5), &[0; 8], sealed).is_err(),
            "the header is authenticated"
        );
        let next = audio_packet(&key, 6, false, 0xBEF0, 0x01020464, 0xCAFE, &payload);
        assert_eq!(next[1], 0x60);
    }

    #[test]
    fn a_sync_packet_names_the_frame_playing_now() {
        let packet = sync_packet(true, 100_000, 66_150, 0x1122_3344_5566_7788);
        assert_eq!(&packet[..4], [0x90, 0xD4, 0, 7]);
        assert_eq!(u32::from_be_bytes(packet[4..8].try_into().unwrap()), 33_850);
        assert_eq!(&packet[8..16], 0x1122_3344_5566_7788u64.to_be_bytes());
        assert_eq!(
            u32::from_be_bytes(packet[16..20].try_into().unwrap()),
            100_000
        );
        assert_eq!(sync_packet(false, 10, 20, 0)[0], 0x80);
        assert_eq!(
            u32::from_be_bytes(sync_packet(false, 10, 20, 0)[4..8].try_into().unwrap()),
            10u32.wrapping_sub(20),
            "wraps like RTP time"
        );
    }

    #[test]
    fn a_timing_request_is_answered_with_its_own_send_time() {
        let mut request = [0u8; 32];
        request[0] = 0x80;
        request[1] = 0xD2;
        request[24..32].copy_from_slice(&42u64.to_be_bytes());
        let reply = timing_reply(&request, 99).unwrap();
        assert_eq!(&reply[..4], [0x80, 0xD3, 0, 7]);
        assert_eq!(&reply[8..16], 42u64.to_be_bytes());
        assert_eq!(&reply[16..24], 99u64.to_be_bytes());
        assert_eq!(&reply[24..32], 99u64.to_be_bytes());
        assert_eq!(timing_reply(&request[..20], 1), None);
        request[1] = 0xD4;
        assert_eq!(timing_reply(&request, 1), None);
    }

    #[test]
    fn a_lost_packet_is_found_and_wrapped_for_resending() {
        let request = [0x80, 0xD5, 0, 1, 0x12, 0x34, 0, 2];
        assert_eq!(retransmit_request(&request), Some((0x1234, 2)));
        let mut backlog = Backlog::new(4);
        backlog.keep(0x1234, vec![0x80, 0x60, 0x12, 0x34, 9]);
        backlog.keep(0x1238, vec![1]);
        assert_eq!(backlog.get(0x1234), None, "overwritten by a newer packet");
        assert_eq!(backlog.get(0x1238), Some(&[1][..]));
        assert_eq!(
            resend(&[0x80, 0x60, 0x12, 0x34, 9]),
            [0x80, 0xD6, 0x12, 0x34, 0x80, 0x60, 0x12, 0x34, 9]
        );
    }

    #[test]
    fn the_clock_counts_in_ntp_units() {
        let clock = Clock::new();
        let later = clock.at(clock.origin + Duration::from_millis(1500));
        assert_eq!(later - clock.ntp, (1 << 32) + (1 << 31));
        assert!(clock.ntp >> 32 > NTP_UNIX, "after 1970");
    }
}
