# Kopuz for Windows (WinUI 3)

A native Windows frontend for `kopuzd`, written in C# with WinUI 3 and the Windows App SDK. It
talks to the daemon only through the gRPC contract in `shared/proto/proto/kopuz.proto`, using
`Grpc.Net.Client` over the daemon's named pipe.

## Building

It is a .NET project, outside every Cargo workspace. It needs Windows 10 1809 or newer and the
.NET 8 SDK; Visual Studio 2022 with the WinUI workload works too. The client and messages are
generated from the shared proto at build time by `Grpc.Tools`.

```powershell
dotnet build apps/winui/Kopuz.WinUI.csproj -c Release -p:Platform=x64
```

The project is unpackaged and includes the Windows App SDK runtime. The `WinUI` workflow
builds x64 and ARM64 on changes to this folder or the proto.

To build a debug daemon and the app and start them in one step, run `.\scripts\winui.ps1` from the repo root
(`-Configuration Debug` and `-Platform ARM64` are optional). The debug daemon keeps its own `kopuz-debug.db`.

Run the frontend with `kopuzd.exe` already on `PATH`, or point it at a daemon built from this checkout:

```powershell
cargo build -p kopuz-kopuzd
$env:KOPUZD = (Resolve-Path target/debug/kopuzd.exe).Path
& apps/winui/bin/x64/Release/net8.0-windows10.0.19041.0/Kopuz.exe
```

To use the normal Kopuz library, run WinUI alongside an existing stable `kopuzd` session or
bundle a same-architecture **release** daemon with the build. A release daemon uses the same
library, settings, and pipe as the stable GPUI app.

```powershell
cargo build -p kopuz-kopuzd --release
$daemon = (Resolve-Path target/release/kopuzd.exe).Path
dotnet publish apps/winui/Kopuz.WinUI.csproj -c Release -r win-x64 --self-contained true -p:Platform=x64 "-p:KopuzDaemonPath=$daemon"
```

Start `Kopuz.exe` in the publish directory. Keep `kopuzd.exe` and the other published files
beside it.

First-launch setup offers a Music step before Appearance. **Windows native** is selected by
default and uses the WinUI navigation rail and Mica. **Kopuz (GPUI)** uses top navigation,
a black background, and the original Kopuz accent. To switch from Windows native, open
**Settings → Appearance → Look**. The GPUI-style layout has an Appearance button.

Windows native follows the Windows app theme and accent by default. Use
**Settings → App theme** for a light or dark override. The mini-player button opens a
Windows compact overlay, which stays above other windows until you restore the full player.

## Layout

```
apps/winui/
  Kopuz.WinUI.csproj   the project, and the proto copy described below
  App.xaml             the application and its resources
  MainWindow.xaml      top navigation, playlists, catalog, queue, and the player bar
  Daemon.cs            the connection: pipe, event stream, player state, commands
```

## Connecting to the daemon

- The pipe is `\\.\pipe\kopuz-<user SID>`, matching `proto::pipe::default_name` for stable
  builds (nightly is `kopuz-nightly-<SID>`). Its security descriptor only admits the owner, which
  is the access control. Pipe names are global, so after connecting `Daemon` checks that the pipe
  is owned by the current user, like the Rust client, before speaking to it.
- `SocketsHttpHandler.ConnectCallback` opens the pipe, and the channel's address is
  `http://localhost`, so `:authority` is `localhost`. The daemon's HTTP/2 server rejects an
  authority it cannot parse.
- When nothing answers, `Daemon` starts `kopuzd --socket \\.\pipe\… --exit-with-app` from `KOPUZD`,
  beside the app, or `PATH`, like `client::launch`. A release should ship `kopuzd.exe` beside
  `Kopuz.exe`.
- `Subscribe` is the one event stream: `PlayerState`, `Position` (anchor plus the daemon's clock;
  keep one offset and interpolate), `QueueChanged`, `LibraryInvalidated`, `Resync` (re-read
  everything), `Notice`, job progress, `ConfigChanged`, `SourceStatus`, `NetworkStatus`. When it
  ends, reconnect and re-read.

### The proto copy

protoc's C# generator gives every optional field a `ClearX()` method. `TrackMetadataPatch` has an
optional `track_number` and also a `clear_track_number` flag, whose property is `ClearTrackNumber`
too (the same for disc number), so the generated code does not compile. The project compiles a
copy under `obj/proto` with those two flags renamed to `unset_*`. Binary protobuf only carries
field numbers, so the wire is unchanged.

## Frontend coverage

- Library has native Songs, Albums, Artists, Genres, Favorites, and Playlists views (grid and
  list layouts), with paged feeds, filtering, sorting, and multi-select bulk actions. Home
  supports customizable section ordering, featured hero height, and source catalog feeds.
- The player provides pointer-scrubbable seeking with buffered-range and SponsorBlock markers,
  volume with compact popout, shuffle, repeat, sleep timer, playback speed, queue reordering,
  quick integration controls, and plain, synced, word-synced, or romanized lyrics.
- Now Playing supports fullscreen, ambient mode, visualizer, cover-art or custom backgrounds,
  and side tabs for lyrics, queue, and plugin panels.
- Search offers suggestions, recent history, source-specific filters, and continuation paging.
  Discover and Radio support catalog shelves, station directory search, pins, and stream selection.
- Music sources can be added, configured (including secret fields and remote folder browsing),
  selected, tested, signed in/out, and uploaded to directly from the Sources view.
- Playlists support folders, breadcrumbs, drag-and-drop and keyboard reordering, cover art,
  and M3U/CSV/link imports.
- Settings exposes typed daemon edits across Appearance (including custom, community, system,
  album-art, and live file themes), Playback (EQ, ReplayGain, crossfade, SponsorBlock), Lyrics,
  Library, Integrations (including live integration controls), Plugins, and General (updates,
  startup, shortcuts, Hub/network settings, and log export).
- Ctrl+K opens the command palette with `>`, `@`, `#`, and `:` prefixes, match highlighting,
  and recent history in `%LOCALAPPDATA%\Kopuz\WinUI\palette.json`.
- Activity shows live background tasks, offline downloads, chronological listening history,
  and multi-span listening recaps. Hub supports account sign-in, E2EE sync, device management,
  and real-time Jam sessions with shared queue controls.
- Downloader supports URL downloads, search, format selection, active download queues, and history.

## i18n

Shared translations live in `apps/common/i18n/locales/*.ftl` and WinUI-specific keys live in
`apps/winui/locales/*.ftl` (verified for key parity by `scripts/check_winui_locales.ps1`).
WinUI supports all 28 locales with live language switching, RTL mirroring (`ar`, `he`), and
Fluent variable/plural formatting.

## Window diagnostics

Nightly writes window events and a 30-second UI heartbeat to
`%LOCALAPPDATA%\kopuz-nightly\logs\winui.log`. Timestamps use UTC. The log records
connection and playback state without song titles, account names or URLs. At 512 KiB
it rotates to `winui.previous.log`, replacing the previous copy.

Set `KOPUZ_WINDOW_LOG=0` before launch to disable this trace or `KOPUZ_WINDOW_LOG=1`
to enable it on stable under `%LOCALAPPDATA%\kopuz\logs`. Managed exception details
are kept in `logs\crash.log` under the channel directory (`%LOCALAPPDATA%\kopuz\logs\crash.log`
or `%LOCALAPPDATA%\kopuz-nightly\logs\crash.log`). Native crashes can bypass that handler.
Match the process ID and timestamp with Windows Event Viewer.
