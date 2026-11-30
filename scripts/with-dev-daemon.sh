#!/usr/bin/env bash
# Usage: with-dev-daemon.sh <command...>. Runs the command against a debug kopuzd on a socket of its own, so a
# development run of the legacy app never attaches to the daemon serving the real library. The daemon outlives
# `dx serve` rebuilds and stops with the command.
set -euo pipefail

runtime_dir="${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}"
export KOPUZ_SOCKET="${KOPUZ_SOCKET:-$runtime_dir/kopuzd-legacy-dev.sock}"
target="${CARGO_TARGET_DIR:-target}"

cargo build -p kopuz-kopuzd --bin kopuzd
rm -f "$KOPUZ_SOCKET"

# Its own process group, so stopping it reaches the daemon rather than only a wrapper.
set -m
"$target/debug/kopuzd" --socket "$KOPUZ_SOCKET" &
daemon=$!
stop() { kill -- -"$daemon" 2>/dev/null || true; }
trap stop EXIT INT TERM

for _ in $(seq 1 100); do
    [ -S "$KOPUZ_SOCKET" ] && break
    kill -0 "$daemon" 2>/dev/null || { echo "the daemon exited before it listened" >&2; exit 1; }
    sleep 0.2
done

"$@"
