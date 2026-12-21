//! Audio playback engine for Kopuz: player state machine, decoder, equalizer,
//! system media controls, and audio output via cpal / symphonia.

pub mod decoder;
pub mod engine;
pub mod eq;
pub(crate) mod ffmpeg;
pub mod meter;
pub mod output;
pub mod player;
pub(crate) mod replaygain;
pub mod spectrum;
pub mod systemint;

pub use output::{OutputDevice, OutputKind, OutputRoute, output_devices};
