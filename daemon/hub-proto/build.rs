//! Compiles synced copies of the Kopuzer hub `.proto` schemas with pure-Rust
//! `protox`, so offline/Nix/Flatpak builds never require a system `protoc`.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let protos = [
        "proto/kopuzer/v1/auth.proto",
        "proto/kopuzer/v1/sync.proto",
        "proto/kopuzer/v1/remote.proto",
        "proto/kopuzer/v1/jam.proto",
    ];
    let descriptors = protox::compile(protos, ["proto"])?;
    tonic_build::configure().compile_fds(descriptors)?;
    for proto in protos {
        println!("cargo:rerun-if-changed={proto}");
    }
    Ok(())
}
