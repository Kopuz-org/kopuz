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
pub(crate) mod resampler;
pub mod spectrum;
pub mod systemint;

pub use engine::SignalPath;
pub use output::{OutputDevice, OutputKind, OutputMode, OutputRoute, output_devices};
