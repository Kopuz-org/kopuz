//! Google Cast as a place for the daemon's own output: receivers found over mDNS, a CASTV2
//! connection that has the Default Media Receiver play a live WAV stream once the receiver
//! proved it is a certified Cast device, and the LAN HTTP server that stream comes from. The engine keeps the queue, decoding, DSP and gapless
//! transitions; the receiver only hears the result, a few seconds behind.

mod auth;
mod controller;
mod discovery;
#[cfg(test)]
mod fake_receiver;
mod frame;
mod message;
mod session;
mod sink;
mod stream;

pub use discovery::{Device, Discovery};
pub use sink::CastSink;

/// Every Cast target id starts with it, followed by the receiver's id.
pub const PREFIX: &str = "cast:";
