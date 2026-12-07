#!/usr/bin/env bash
# Cross-compile the daemon core (../core) for arm64 Android and place it in a jniLibs tree.
#   scripts/build-core.sh <jniLibs dir>
set -euo pipefail

out=${1:?usage: build-core.sh <jniLibs dir>}
here=$(cd "$(dirname "$0")/.." && pwd)

# rustup's toolchain, not a nix rustc without the Android target.
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=../../kopuz/mobile/scripts/env.sh
. "$here/../kopuz/mobile/scripts/env.sh"

cargo build --release --target aarch64-linux-android --manifest-path "$here/core/Cargo.toml"
mkdir -p "$out/arm64-v8a"
cp "$here/core/target/aarch64-linux-android/release/libkopuz_compose.so" "$out/arm64-v8a/"
