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
