# Kopuz for macOS (SwiftUI)

A native macOS frontend for `kopuzd`, written in SwiftUI. It talks to the daemon only through the
gRPC contract in `shared/proto/proto/kopuz.proto`, using [grpc-swift 2](https://github.com/grpc/grpc-swift-2)
over the daemon's Unix socket.

## Building

It is a Swift package, outside every Cargo workspace. It needs Xcode 26 or newer, macOS 15, and
`protoc` on `PATH` (or `PROTOC_PATH`); the client and messages are generated from the shared proto
at build time by grpc-swift-protobuf's build plugin.

```sh
./bundle.sh            # build/Kopuz.app, release
./bundle.sh debug
KOPUZD=/path/to/kopuzd ./bundle.sh   # ship a kopuzd inside the app
open build/Kopuz.app
```

`bundle.sh` builds with SwiftPM's native build system on purpose. The default build system stamps
the deployment target (15.0) as the SDK version in the binary, and macOS 26 and later then run the
app in compatibility mode, with the controls from before Liquid Glass. Check with
`otool -l build/Kopuz.app/Contents/MacOS/Kopuz | grep -A3 LC_BUILD_VERSION`: `sdk` must be 26 or
newer.

From the nix dev shell, run it with a clean environment so Swift does not pick up nix's compiler
flags, for example `env -i HOME=$HOME PATH=/usr/bin:/bin:/opt/homebrew/bin ./bundle.sh`.

## Layout

```
apps/swiftui/
  Package.swift
  Sources/KopuzProto/   the contract: a symlink to kopuz.proto plus the generator config
  Sources/Kopuz/
    Daemon.swift        the connection: socket, event stream, player state, commands
    Shell.swift         window state: sidebar selection, navigation path, search, inspector
    ContentView.swift   NavigationSplitView, toolbar search, source menu, inspector
    PlayerBar.swift     the floating glass player bar
    HomePage.swift, LibraryPage.swift, DetailPages.swift, SearchPage.swift, InspectorPane.swift
    Artwork.swift, Components.swift   covers, track rows, tiles, shelves
```

## Look

The information architecture is the GPUI app's: a sidebar with Home, Library, Favorites and
Playlists, search in the toolbar, the source switcher at the top right, and a three-part player
bar. The chrome is the system's own: `NavigationSplitView`, a unified toolbar with `.searchable`,
a `Table` for songs, an `.inspector` for Up Next and Lyrics, SF Symbols, the accent color, and
Liquid Glass on the player bar from macOS 26 (a material panel before it).

## Connecting to the daemon

- The socket is `KOPUZ_SOCKET`, else `~/Library/Caches/kopuz/kopuzd.sock`, or `kopuzd.sock` under
  `KOPUZ_RUNTIME_DIR`, matching `proto::default_socket_path`. Its 0600 mode is the access control.
- The transport sets `:authority` to `localhost`. Left alone, grpc-swift sends the socket path,
  which the daemon's HTTP/2 server rejects as malformed.
- When nothing answers, `Daemon` starts `kopuzd --socket … --exit-with-app` from `KOPUZD`, beside
  the binary, or `PATH`, like `client::launch`. An app bundle should ship kopuzd beside itself.
- `Subscribe` is the one event stream: `PlayerState`, `Position` (anchor plus the daemon's clock;
  keep one offset and interpolate), `QueueChanged`, `LibraryInvalidated`, `Resync` (re-read
  everything), `Notice`, job progress, `ConfigChanged`, `SourceStatus`, `NetworkStatus`. When it
  ends, reconnect and re-read.

## Pages, in order

1. Shell: window, sidebar, toolbar search, source menu, player bar, Controls menu. *(done)*
2. Library: songs table, albums, artists and playlists, and album, artist and playlist pages.
   *(done; whole tables are read up front, paging comes with large libraries)*
3. Playback: seek, volume, shuffle and repeat, Up Next and synced lyrics in the inspector.
   *(done; queue editing, drag to the queue and media keys are next)*
4. Search, with filters from the source's capabilities. *(songs and albums done; filters next)*
5. Now Playing: a full-window player.
6. Discover and Radio, gated on `SourceCapabilities`, never on a service name.
7. Sources: one generic form for each service's `FieldSpec`s, then check, probe, save and sign in.
8. Settings as a Settings scene: typed `ConfigEdit`s, locked keys shown as locked with their source.
9. Plugin panels: one renderer for `PanelBlock`s.
10. The long tail: downloads and offline, jobs, playlist editing, the metadata editor, stats,
    Hub/Jam and themes.

## i18n

Translations live in `apps/common/i18n/locales/*.ftl`. The daemon also sends `Text` values that
are a key or a literal, so keys must resolve at runtime. The plan is to generate a String Catalog
from the Fluent files at build time (the same generator Android needs) rather than hand-maintain a
second set of strings.

## Open questions

- An Xcode project (or `xcodegen`) for a real `.app` with kopuzd bundled, signing and notarization.
- How this relates to the GPUI app on macOS: replace it or sit beside it.
- Whether to share the Rust client through FFI later instead of a second gRPC client.
