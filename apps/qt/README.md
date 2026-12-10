# Kopuz for Qt

A Qt 6 desktop frontend for `kopuzd`, written in QML with a thin Rust layer through
[cxx-qt](https://github.com/KDAB/cxx-qt). KDE/Plasma is the first target, then macOS and Windows.

Like every frontend it talks to the daemon only through the gRPC contract. The Rust side is small:
it connects with the existing `apps/common/client` crate (socket discovery, starting `kopuzd` when
nothing answers, named pipes on Windows), then serves the whole contract to QML as protobuf JSON
on a loopback HTTP endpoint guarded by a random token. QML calls any method by name,
`Api.call("GetTracks", { page: { limit: 50 } }, done)`, and the event stream arrives as JSON on
the `Daemon` singleton. Covers and their Material palettes come from the same endpoint.

There are two looks, picked by the shared `ui_style` setting and offered on the first-run setup
screen. Kopuz, the default, is the original: the sections as tabs on the top bar or down a sidebar, flat
panes, the Continue card and Listen now cards on Home, numbered track tables, and the classic
player bar with its accent seek bar, in the colors of the chosen Kopuz theme. Material 3 Expressive matches
the GPUI app's Material skin: the navigation drawer, the morphing play button, the wavy slider,
shape-morphing buttons and the spring curves, with the scheme taken from the playing song's cover.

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
  build.rs        the QML module (URI `Kopuz`)
  src/daemon.rs   the `Daemon` singleton: connection, event stream, the local endpoint's base URL
  src/link.rs     the generic gRPC codec between JSON and the contract's descriptors
  src/server.rs   the loopback endpoint: /call/<Method>, /art, /palette
  src/palette.rs  a cover's Material scheme
  qml/            Store (state from the event stream), Api, Nav, Theme, then pages and components
```

## What it does

Home, Discover, Search (with suggestions), Library (songs, favorites, albums, artists, playlists,
genres, folders), Radio, the source's own pages, album, artist and playlist pages, Listening
stats and Downloads. The player bar and the full Now Playing view, with the queue, synced lyrics
and plugin panels in a side pane. Song, album and playlist menus carry ratings, playlists, edit
info, downloads, Jam and plugin actions. Settings covers every category: playback, sound and the
equalizer, lyrics, sources with their forms and sign-in, the Hub account and Jam, integrations,
plugins and the advanced options. Locked settings say which file or variable holds them.

For a look at one page without clicking through, pass `--page`, such as `--page library:genres`,
`--page settings:sources` or `--page home,nowplaying`. `style:kopuz` or `style:material` pins a
look, `nav:top` or `nav:left` the navigation, without touching the setting, `setup` or `setup:<step>` opens the setup screen, and `nosetup`
keeps it closed.

## i18n

Strings resolve through `apps/common/i18n` (Fluent, 28 locales, `en.ftl` the baseline), the same
crate the other desktop frontends use. The daemon also sends `Text` values that are either a key or
a literal, so lookups happen at runtime. QML gets them through an invokable `t(key, args)` on a
small bridge object.

## Open questions

- Whether this replaces the GPUI app on Linux or sits beside it.
- Packaging: a nix dev shell (`nix develop .#qt`), the Flatpak, and wiring it into
  `scripts/pin-frontend.sh` like the other frontends.
