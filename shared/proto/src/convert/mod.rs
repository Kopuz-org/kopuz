//! Lossless conversion between the `api` types and the generated wire
//! types, split by the same domains the `api` crate uses. Each module owns
//! both directions for its types and the round-trip test that guards them:
//! every `api` value must survive api -> proto -> api unchanged.
//!
//! The functions are re-exported flat, so callers stay on `convert::name`.

mod catalog;
mod config;
mod config_edit;
mod enums;
mod error;
mod events;
mod hub;
mod jobs;
mod library;
mod player;
mod playlists;
mod plugins;
mod prefs;
mod queue;
mod schema;
mod service;
mod sources;

#[cfg(test)]
mod fixtures;

pub use catalog::*;
pub use config::*;
pub use config_edit::*;
pub use enums::*;
pub use error::*;
pub use events::*;
pub use hub::*;
pub use jobs::*;
pub use library::*;
pub use player::*;
pub use playlists::*;
pub use plugins::*;
pub use prefs::*;
pub use queue::*;
pub use schema::*;
pub use service::*;
pub use sources::*;
