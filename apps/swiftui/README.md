# Kopuz for macOS (SwiftUI)

A native macOS frontend for `kopuzd`, written in SwiftUI. It talks to the daemon only through the
gRPC contract in `shared/proto/proto/kopuz.proto`, using [grpc-swift 2](https://github.com/grpc/grpc-swift-2)
over the daemon's Unix socket.

## Building

It is a Swift package, outside every Cargo workspace. It needs Xcode 16 or newer (Swift 6),
macOS 15, and `protoc` on `PATH` (or `PROTOC_PATH`); the client and messages are generated from
the shared proto at build time by grpc-swift-protobuf's build plugin.

```sh
swift run
```

From the nix dev shell, run it with a clean environment so Swift does not pick up nix's compiler
flags, for example `env -i HOME=$HOME PATH=/usr/bin:/bin:/opt/homebrew/bin swift run`.

## Layout

```
apps/swiftui/
  Package.swift
  Sources/KopuzProto/   the contract: a symlink to kopuz.proto plus the generator config
  Sources/Kopuz/        the app: Daemon (connection and state), views
```

## Connecting to the daemon

- The socket is `~/Library/Caches/kopuz/kopuzd.sock`, or `kopuzd.sock` under `KOPUZ_RUNTIME_DIR`,
  matching `proto::default_socket_path`. Its 0600 mode is the access control.
- The transport sets `:authority` to `localhost`. Left alone, grpc-swift sends the socket path,
  which the daemon's HTTP/2 server rejects as malformed.
- When nothing answers, `Daemon` starts `kopuzd --socket … --exit-with-app` from `KOPUZD`, beside
  the binary, or `PATH`, like `client::launch`. An app bundle should ship kopuzd beside itself.
- `Subscribe` is the one event stream: `PlayerState`, `Position` (anchor plus the daemon's clock;
  keep one offset and interpolate), `QueueChanged`, `LibraryInvalidated`, `Resync` (re-read
  everything), `Notice`, job progress, `ConfigChanged`, `SourceStatus`, `NetworkStatus`. When it
  ends, reconnect and re-read.

## Pages, in order

1. Shell: window, sidebar, player bar. *(this PR: the window, sidebar and a working player bar)*
2. Library: tracks, albums, artists, playlists (paged), and their detail pages.
3. Playback: queue, seek, volume, shuffle and repeat; the menu bar's Controls menu and media keys.
4. Search, with filters from the source's capabilities.
5. Now Playing: synced lyrics and favorites.
6. Home, Discover and Radio, gated on `SourceCapabilities`, never on a service name.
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
