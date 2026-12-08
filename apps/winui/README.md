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

Run the frontend with `kopuzd.exe` already on `PATH`, or point it at a daemon built from this checkout:

```powershell
cargo build -p kopuz-kopuzd
$env:KOPUZD = (Resolve-Path target/debug/kopuzd.exe).Path
& apps/winui/bin/x64/Release/net8.0-windows10.0.19041.0/Kopuz.exe
```

The first-launch setup screen includes an Appearance step. **Windows native** is selected by
default and uses the WinUI navigation rail and Mica. **Kopuz (GPUI)** uses top navigation,
a black background, and the original Kopuz accent. Switch between them at any time with
the Appearance button.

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

## Pages, in order

1. Shell: top navigation, playlists and queue panes, and a player bar with seek, volume, shuffle and repeat.
2. Library: Home shows recently added albums. Library and Favorites show paged tracks, and album
   and playlist entries open their track lists.
3. Playback: queue editing, media keys, and the system media overlay through `SystemMediaTransportControls`.
4. Search: tracks and albums, with source-specific filters still to port.
5. Now Playing: synced lyrics and favorites.
6. Home, Discover and Radio, gated on `SourceCapabilities`, never on a service name.
7. Sources: one generic form for each service's `FieldSpec`s, then check, probe, save and sign in.
8. Settings: typed `ConfigEdit`s; locked keys render as locked rows citing their file or env var.
9. Plugin panels: one renderer for `PanelBlock`s.
10. The long tail: downloads and offline, jobs, playlist editing, the metadata editor, stats,
    Hub/Jam and themes.

## i18n

Translations live in `apps/common/i18n/locales/*.ftl`. The daemon also sends `Text` values that
are a key or a literal, so keys must resolve at runtime. The plan is to generate `.resw` files from
the Fluent ones at build time rather than hand-maintain a second set of strings.

## Open questions

- Packaging: MSIX or the current unpackaged build with an installer, and where `kopuzd.exe` comes
  from in CI.
- How this relates to the GPUI app on Windows: replace it or sit beside it.
- Whether to share the Rust client through FFI later instead of a second gRPC client.
