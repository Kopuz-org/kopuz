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
**Settings → Change Kopuz layout**. The GPUI-style layout has an Appearance button.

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

- Library has native Tracks, Albums, Artists, and Playlists selectors, with paged tracks and
  album and artist detail views. The native library supports filtering, sorting, and
  selecting tracks for queue or playlist actions. Home shows recently added albums.
- The player provides seek, volume, shuffle, repeat, queue reordering, and plain or synced
  lyrics. Select the current cover or track title to open Now Playing with a larger cover,
  album navigation, favorites, lyrics, and queue controls. The daemon
  supplies Windows media keys and its system media session.
- Search offers suggestions and source-specific filters. Search and Discover can follow
  catalog entries and continuation tokens. The native Radio view offers station search,
  pins, and stream selection.
- Music sources can be added, configured, selected, tested, and signed in from daemon-provided
  forms. The native setup and source manager can add a folder directly with the Windows
  folder picker. Library commands expose refresh,
  background jobs, downloads, and offline mode.
- You can create, rename, and delete playlists, and add tracks to them from the context menu.
  The native library supports playlist folders and moving or removing individual playlist
  entries. Playback settings use typed daemon edits, expose Windows audio output selection,
  and identify the layer managing a locked setting.
- Ctrl+K opens the command palette, as in the GPUI app: transport and queue commands, places, playlists, and
  library search in one box. A leading `>`, `@`, `#` or `:` narrows it to commands, artists, albums or
  playlists. Recent commands and searches are kept in `%LOCALAPPDATA%\Kopuz\WinUI\palette.json`. Ctrl+E still
  focuses the search box.
- The track details editor supports metadata and cover art on sources that allow tag editing.
  Listening history shows the last 30 days of plays and top tracks.

The remaining parity work includes Home customization, more advanced library filters,
GPUI's fullscreen modes, the rest of Settings,
downloader search and history, plugin panels, advanced statistics, Hub/Jam, and themes.
See the [GPUI parity checklist](../kopuz/docs/PARITY.md) for the individual flows.

## i18n

Translations live in `apps/common/i18n/locales/*.ftl`. WinUI resolves simple daemon-provided
labels from the embedded English baseline. Localized app strings and full Fluent formatting
are still to port.

## Open questions

- Packaging: MSIX or the current unpackaged build with an installer, and how CI supplies
  `KopuzDaemonPath` for each architecture.
- How this relates to the GPUI app on Windows: replace it or sit beside it.
- Whether to share the Rust client through FFI later instead of a second gRPC client.

## Window diagnostics

Nightly writes window events and a 30-second UI heartbeat to
`%LOCALAPPDATA%\kopuz-nightly\logs\winui.log`. Timestamps use UTC. The log records
connection and playback state without song titles, account names or URLs. At 512 KiB
it rotates to `winui.previous.log`, replacing the previous copy.

Set `KOPUZ_WINDOW_LOG=0` before launch to disable this trace or `KOPUZ_WINDOW_LOG=1`
to enable it on stable under `%LOCALAPPDATA%\kopuz\logs`. Managed exception details
are kept separately in `WinUI\crash.log` under the channel directory. Native crashes
can bypass that handler. Match the process ID and timestamp with Windows Event Viewer.
