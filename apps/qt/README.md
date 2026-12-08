# Kopuz for Qt

A Qt 6 desktop frontend for `kopuzd`, written in QML with a thin Rust layer through
[cxx-qt](https://github.com/KDAB/cxx-qt). KDE/Plasma is the first target, then macOS and Windows.

Like every frontend it talks to the daemon only through the gRPC contract. The Rust side is the
existing `apps/common/client` crate, so this app gets socket discovery, starting `kopuzd` when
nothing answers, Windows named pipes and the event stream for free. QML never sees protobuf types:
each page gets a QObject from `src/` that exposes plain properties and invokables.

## Why cxx-qt and not qtgrpc

Qt ships its own gRPC client, and the first cut of this app used it. It cannot reach `kopuzd`:

- Over a Unix socket, `QGrpcHttp2Channel` sends an empty HTTP/2 `:authority`, and the daemon's
  `h2` server resets every such stream as malformed. Qt has no option to set it.
- It has no transport for Windows named pipes, which is how `kopuzd` listens on Windows.

Going through the Rust client sidesteps both and keeps one client implementation for every
desktop frontend.

## Building

The app is its own Cargo workspace, outside the root one, like `apps/kopuz`. It needs Qt 6.8 or
newer with Qt Quick and Qt Quick Controls; cxx-qt finds Qt through `qmake6` on `PATH`, or `QMAKE`.

```sh
QMAKE=$(command -v qmake6) cargo run
```

On macOS, build outside the nix dev shell when Qt comes from Homebrew: its headers are include
shims that only work with Apple's clang.

## Layout

```
apps/qt/
  build.rs       the QML module (URI `Kopuz`) and the bridged Rust files
  src/main.rs    QGuiApplication + QQmlApplicationEngine
  src/daemon.rs  the `Daemon` singleton: connection, player state, transport commands
  qml/           pages and components
```

## Connecting to the daemon

- `client::default_socket_path()` names the socket (`$XDG_RUNTIME_DIR/kopuz/kopuzd.sock` on
  Linux, a per-user named pipe on Windows). The socket's 0600 mode is the access control.
- `client::launch::start` starts `kopuzd --socket … --exit-with-app` when nothing answers.
- `api.events()` is the one event stream: `PlayerState`, `PlayerPosition` (anchor plus the
  daemon's clock; keep one offset and interpolate), `QueueChanged`, `LibraryInvalidated`,
  `Resync` (re-read everything), `Notice`, job progress, `ConfigChanged`, `SourceStatus`,
  `NetworkStatus`. When it ends, reconnect and re-read.
- Every call runs on the client's Tokio runtime; results come back to the Qt thread through
  `CxxQtThread::queue`.

## Pages, in order

1. Shell: window, sidebar (Home, Library, Search, Radio, Playlists, Settings), player bar.
   *(this PR: the window, sidebar and a working player bar)*
2. Library: tracks, albums, artists and playlists as paged `QAbstractListModel`s, plus album,
   artist and playlist pages.
3. Playback: queue (`queue_window` + `edit_queue`), seek, volume, shuffle and repeat.
4. Search, with filters from the source's capabilities.
5. Now Playing: synced lyrics and favorites.
6. Home, Discover and Radio, gated on `SourceCapabilities`, never on a service name.
7. Sources: one generic renderer for each service's `FieldSpec` form, then check, probe, save
   and sign in.
8. Settings: typed `ConfigEdit`s; locked keys render as locked rows citing their file or env var.
9. Plugin panels: one renderer for `PanelBlock`s.
10. The long tail: downloads and offline, jobs, playlist editing, the metadata editor, stats,
    Hub/Jam and themes.

## i18n

Strings resolve through `apps/common/i18n` (Fluent, 28 locales, `en.ftl` the baseline), the same
crate the other desktop frontends use. The daemon also sends `Text` values that are either a key or
a literal, so lookups happen at runtime. QML gets them through an invokable `t(key, args)` on a
small bridge object.

## Open questions

- Kirigami or plain Qt Quick Controls with the platform style. Plain Controls for now.
- Whether this replaces the GPUI app on Linux or sits beside it.
- Packaging: a nix dev shell (`nix develop .#qt`), the Flatpak, and wiring it into
  `scripts/pin-frontend.sh` like the other frontends.
