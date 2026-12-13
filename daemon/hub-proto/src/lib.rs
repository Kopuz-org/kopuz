//! Protobuf & gRPC client/server bindings for the Kopuzer hub (`kopuzer.v1`).
//!
//! The `.proto` files under `proto/kopuzer/v1/` are synced copies from
//! `Kopuz-org/kopuzer` so Kopuz builds with its workspace `tonic` version and
//! works cleanly in offline packaging environments.

#[allow(clippy::all)]
pub mod v1 {
    tonic::include_proto!("kopuzer.v1");
}

pub use tonic;
