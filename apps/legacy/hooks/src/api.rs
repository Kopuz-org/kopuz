//! The daemon handle every hook reads through.
//!
//! Provided once by the app: a `GrpcApi` over the daemon's socket.

use std::sync::Arc;

use dioxus::prelude::*;

pub fn use_api() -> Arc<dyn api::KopuzApi> {
    use_context::<Arc<dyn api::KopuzApi>>()
}

/// The same handle from an event handler, where hooks cannot run.
pub fn consume_api() -> Arc<dyn api::KopuzApi> {
    consume_context::<Arc<dyn api::KopuzApi>>()
}
