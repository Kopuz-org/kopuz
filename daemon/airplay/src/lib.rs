//! AirPlay 2 as a place for the daemon's own output: receivers found over mDNS, paired over
//! HAP (transiently, or once with a PIN into stored [`Credentials`]), and sent a realtime ALAC
//! stream encrypted with a per-session key, timed against this sender's NTP clock. The engine
//! keeps the queue, decoding, DSP and gapless transitions; the receiver only hears the result,
//! a moment behind.

mod crypto;
mod discovery;
#[cfg(test)]
mod fake_receiver;
mod pairing;
mod rtp;
mod rtsp;
mod secure;
mod session;
mod sink;
mod srp;
mod timeline;
mod tlv;

pub use discovery::{Device, Discovery};
pub use pairing::{Credentials, Pairing};
pub use sink::AirPlaySink;

/// Every AirPlay target id starts with it, followed by the receiver's id.
pub const PREFIX: &str = "airplay:";

/// How a failure reads when the receiver turned the pairing down: a wrong PIN while pairing,
/// or stored credentials it no longer knows when connecting.
pub const REFUSED: &str = "the receiver refused the pairing";

/// Whether `reason`, from [`Pairing::finish`] or [`AirPlaySink::connect`], is that refusal.
pub fn refused(reason: &str) -> bool {
    reason.contains(REFUSED)
}

/// How a failure reads when the receiver at a paired address no longer proves the identity
/// and key it was paired with, as after a reset. It is not trusted; the pairing is spent.
pub const CHANGED: &str = "the receiver no longer matches its pairing";

/// Whether `reason`, from [`AirPlaySink::connect`], is that mismatch.
pub fn changed(reason: &str) -> bool {
    reason.contains(CHANGED)
}
