# Frame-time scenarios

Scripted scrolls, page switches, typing and a live resize, measured inside the app and in a stock
SwiftUI app with the same rows and covers (`baseline/Baseline.swift`), so a number can be read
against what SwiftUI costs on its own.

Building with `KOPUZ_PERF=1` compiles `Sources/Kopuz/PerfHarness.swift` and `PerfScenarios.swift`
into the app; a normal build leaves them out.

## Data

`PERF_DIR` holds the test library and the run state:

- `library/`: tagged audio files with embedded covers, scanned by a private `kopuzd`;
- `covers/NNN.jpg` and `baseline-tracks.json`: the same albums for the baseline
  (`[{title, artist, album, cover}]`, cover the index of the jpg);
- `run/`, `home/`, `results/`: written by `run.sh`. The daemon gets its own socket, database and
  config there and keeps running between runs; stop it with `pkill -f -- "--socket $PERF_DIR/run/d.sock"`.

## Running

    PERF_DIR=... perf/run.sh <label> [kopuz|baseline|both]   # all scenarios, 3 rounds
    PERF_DIR=... perf/ab.sh <label> songs-scroll,resize       # Kopuz only, 2 rounds, short table

`KOPUZ_PERF_ONLY` picks scenarios, `KOPUZ_PERF_ROUNDS` the rounds, `KOPUZ_PERF_SPEED` the scroll
speed in points per frame (default 40). `KOPUZ_PERF_SHOTS=<dir>` first saves the window at the top
and part way down Songs and Albums, for checking that a change leaves the look alone.

Set `KOPUZ_PERF_ONLY=split` alone to measure navigation, document scrolling and the native
sidebar and inspector toggles on Home, Songs, Albums, album detail and Search. This run
also opens, scrolls and switches tabs in Settings. Use a private defaults domain starting
in Songs with the sidebar visible, a populated queue, an album long enough to scroll,
and tracks matching “Track”. For Instruments, record Frame Lifetimes and Hitches and
align the trace to each JSON line using `start_uptime`. Compare main and render times
separately because they can overlap. The studio's display cannot validate 120 Hz delivery.

Set `KOPUZ_PERF_ONLY=inspector-switch` to measure the first Lyrics load separately from
repeat switches. Each round switches between Lyrics and Up Next twice with 24 frames per
selection. Start with a queued track that has synced lyrics for a representative first load.

The app takes the screen for a minute or more: input is posted to its own window at the display's
refresh rate, and other windows in front slow it down.

## Reading the numbers

Each frame records the main thread's busy wall time (run loop wake to sleep), its CPU time and the
instructions it retired. Wall and CPU time move with the machine's load; instructions do not, so
compare changes on `Minstr/frame` and read the times for what a user would feel. A frame over the
refresh interval is a hitch; `hitch ms/s` is the time over budget per second of scenario.

`perf/profile.py <trace>` splits an Instruments Time Profiler trace by the harness's `scenario`
signposts (subsystem `moe.kopuz.perf`). `run.sh` signs the app with `profiling.entitlements` so
`xctrace record --template "Time Profiler" --launch -- build/Kopuz.app/Contents/MacOS/Kopuz` can
attach; pass the same environment as `run.sh` with `--env`.

## Theme and rendering measurements

Use four private daemon launches with the same library, queue and window size. Set
`KOPUZ_CONFIG_THEME` on the **daemon** to `default`, `nord`, `album-art` and `live`.
For Live set `KOPUZ_CONFIG_LIVE_THEME_PATH` to a file with the same palette as Nord.
Queue the same track with a saturated cover and synced lyrics. The harness writes the
theme reported by the daemon, the scenario start in host uptime and window visibility.
Check those and scroll distances before comparing runs. To compare a dark preset
against System in dark mode, set `KOPUZ_PERF_APPEARANCE=dark` on both launches.
Use `light` for light palettes. This only changes the instrumented app's appearance.

Start the sampler once per batch in the directory containing the JSONL results.
It reads the Apple GPU's utilization counters and WindowServer CPU time without
attaching to the app. Stop the sampler after the last run.

    swiftc -O perf/render.swift -o .build-native/theme-render
    .build-native/theme-render "$(pgrep -x WindowServer | head -1)" > "$results/render.csv" &
    sampler=$!
    export KOPUZ_PERF_ONLY=songs-scroll,albums-scroll,resize,inspector-switch
    export KOPUZ_PERF_ROUNDS=3
    # Run the instrumented build once per daemon with KOPUZ_PERF_OUT="$results/$theme.jsonl".
    kill "$sampler"
    python3 perf/summarize.py "$results/"*.jsonl

WindowServer CPU is milliseconds per frame, estimated from samples within each
scenario. GPU, renderer and tiler percentages are device-wide utilization samples.
They include other applications, overlap in time and can lag short scenarios.
Repeat batches in reverse order on a quiet display. The summary omits rendering
measurements for occluded runs or when there are too few samples.
