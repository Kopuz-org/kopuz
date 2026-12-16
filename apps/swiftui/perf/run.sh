#!/usr/bin/env bash
# Measure the scripted scenarios in Kopuz and in the stock SwiftUI baseline. See README.md.
set -euo pipefail

cd "$(dirname "$0")/.."
out="${PERF_DIR:?set PERF_DIR to a directory holding library/, covers/ and baseline-tracks.json}"
label="${1:?usage: perf/run.sh <label> [kopuz|baseline|both]}"
which="${2:-both}"
rounds="${KOPUZ_PERF_ROUNDS:-3}"
kopuzd="${KOPUZD:-$HOME/build/kopuz-target/release/kopuzd}"
mkdir -p "$out/results" "$out/run"

if [[ "$which" != baseline ]]; then
  KOPUZ_PERF=1 KOPUZD="$kopuzd" ./bundle.sh release >/dev/null
  # get-task-allow lets xctrace attach to the measured build.
  codesign --force --sign - --entitlements perf/profiling.entitlements build/Kopuz.app 2>/dev/null
  socket="$out/run/d.sock"
  if ! pgrep -f -- "--socket $socket" >/dev/null; then
    printf 'music_directory = ["%s/library"]\n' "$out" > "$out/run/settings.toml"
    mkdir -p "$out/home"
    HOME="$out/home" KOPUZ_CONFIG_PATH="$out/run/settings.toml" \
      nohup "$kopuzd" --socket "$socket" --db-path "$out/run/library.db" >"$out/run/daemon.log" 2>&1 &
    sleep 5
  fi
  # The database and config paths keep a daemon the app starts itself off the real library.
  KOPUZ_SOCKET="$socket" KOPUZ_DB_PATH="$out/run/library.db" KOPUZ_CONFIG_PATH="$out/run/settings.toml" \
    KOPUZ_PERF_OUT="$out/results/$label-kopuz.jsonl" KOPUZ_PERF_ROUNDS="$rounds" \
    build/Kopuz.app/Contents/MacOS/Kopuz >"$out/results/$label-kopuz.log" 2>&1
fi

if [[ "$which" != kopuz ]]; then
  mkdir -p "$out/baseline"
  swiftc -O -parse-as-library -DKOPUZ_PERF -target arm64-apple-macos15.0 \
    perf/baseline/Baseline.swift Sources/Kopuz/PerfHarness.swift -o "$out/baseline/Baseline"
  codesign --force --sign - --entitlements perf/profiling.entitlements "$out/baseline/Baseline" 2>/dev/null
  BASELINE_DATA="$out" KOPUZ_PERF_OUT="$out/results/$label-baseline.jsonl" KOPUZ_PERF_ROUNDS="$rounds" \
    "$out/baseline/Baseline" >"$out/results/$label-baseline.log" 2>&1
fi

python3 perf/summarize.py "$out/results/$label-"*.jsonl
