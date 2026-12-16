# Kopuz for macOS (SwiftUI)

**Experimental preview.** GPUI remains the standard macOS release.

A native macOS frontend for `kopuzd`, written in SwiftUI. It talks to the daemon only through the
gRPC contract in `shared/proto/proto/kopuz.proto`, using [grpc-swift 2](https://github.com/grpc/grpc-swift-2)
over the daemon's Unix socket.

## Building

It is a Swift package, outside every Cargo workspace. It needs Xcode 26 or newer, macOS 15, and
`protoc` on `PATH` (or `PROTOC_PATH`); the client and messages are generated from the shared proto
at build time by grpc-swift-protobuf's build plugin. To build the daemon, install the
Rust target for bundled plugins with `rustup target add wasm32-wasip2`.

From the repository root, run `just swiftui test` to test against a release daemon and
`just swiftui build` to produce `apps/swiftui/build/Kopuz.app` with that daemon inside.
The SwiftUI workflow builds and tests this preview separately from stable releases and nightlies.

For a frontend-only build or a specific daemon, run these commands inside `apps/swiftui`.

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

The default signature is ad hoc. For a Developer ID build set `KOPUZ_SIGN_IDENTITY` to a
Developer ID Application identity. Set `KOPUZ_NOTARY_PROFILE` as well to submit the signed app
using a configured notarytool keychain profile and staple the ticket. In-place installation of
stable updates is disabled in preview bundles because the stable disk image contains GPUI.

## Tests

Run the Swift tests from this directory. To include the local playback test, build
the daemon and pass its path to the test runner.

```sh
(cd ../.. && SQLX_OFFLINE=true cargo build -p kopuz-kopuzd)
KOPUZ_TEST_DAEMON="$PWD/../../target/debug/kopuzd" swift test --build-system native --scratch-path .build-native
```

The playback test starts an offline daemon with a temporary database, music folder
and socket. It scans a silent WAV, imports a playlist with a relative path, changes
favorites and checks playback through the event stream. It also probes the source before
saving it, checks the playlist queue, and saves language and theme edits in the temporary profile. Without `KOPUZ_TEST_DAEMON`
only the unit tests run.

## Layout

```
apps/swiftui/
  Package.swift
  bundle.sh             builds Kopuz.app with the native build system and the Fluent catalogs
  Sources/KopuzProto/   the contract: a symlink to kopuz.proto plus the generator config
  Sources/Kopuz/
    Daemon.swift        the connection: socket, event stream, player state, notices, commands
    Appearance.swift    theme editor, community themes, live palettes and macOS appearance
    MusicVideo.swift    song and video switching, muted video synced to daemon playback
    SourceTools.swift   draft tests, remote folder selection and radio registries
    Shell.swift         window state: sidebar selection, navigation path, search, prompts
    Strings.swift       reads the shared Fluent catalogs, for the labels the daemon sends as keys
    ContentView.swift   NavigationSplitView, sidebar, source menu, inspector, overlays
    PlayerBar.swift     the floating glass player bar across the detail column
    NowPlaying.swift    the full-window player, the playlist prompt, the tag editor, the toast
    HomePage.swift, LibraryPage.swift, DetailPages.swift, SearchPage.swift, InspectorPane.swift
    CatalogPages.swift  a source's own feed, pages, albums, playlists and artists; Discover
    MorePages.swift     Radio, Genres and Listening stats
    Downloads.swift     downloads from a link or a search, kept songs, history, downloader options
    Plugins.swift       plugin actions in menus, plugin panels, the plugin catalog
    Hub.swift           the Hub account (sign-in, sync, account key, devices) and Jam
    Extras.swift        folders, account switching, audio output, external devices, ratings, artist info
    Settings.swift      the Settings scene: every daemon setting as a typed ConfigEdit
    SourcesSettings.swift, SchemaForm.swift   sources and integrations from the daemon's FieldSpecs
    Artwork.swift, Components.swift   covers, track rows, tiles, shelves, menus
```

## Look

The information architecture is the GPUI app's: a sidebar with Home, Library, Favorites and
Playlists, search in the toolbar, the source switcher at the top of the sidebar, and a three-part player
bar. The chrome is the system's own: `NavigationSplitView`, a unified toolbar with `.searchable`,
a `Table` for songs, an `.inspector` for Up Next and Lyrics, SF Symbols, the accent color, and
Liquid Glass on the player bar from macOS 26 (a material panel before it).

## Launch options

Pass audio file paths or local file URLs to play them in order. Use `--offline` to
start offline and `--` before a filename beginning with a dash. Set `KOPUZ_ROUTE`
to a route like `albums` or `settings/sources` to open that page at launch.

## Connecting to the daemon

- An explicit `KOPUZ_DAEMON_ADDR=host:port` selects a plaintext TCP connection and
  takes precedence over `KOPUZ_SOCKET`. Both variables select an existing daemon.
  Only use TCP on a trusted network.

- The socket is `KOPUZ_SOCKET`, else `~/Library/Caches/kopuz/kopuzd.sock`, or `kopuzd.sock` under
  `KOPUZ_RUNTIME_DIR`, matching `proto::default_socket_path`. Its 0600 mode is the access control.
- The transport sets `:authority` to `localhost`. Left alone, grpc-swift sends the socket path,
  which the daemon's HTTP/2 server rejects as malformed.
- When nothing answers on the default socket, `Daemon` starts `kopuzd --socket … --exit-with-app` from `KOPUZD`,
  the bundled helper, a sibling executable, an installed Kopuz app or `PATH`. The helper lives at
  `Contents/Helpers/Kopuz.app/Contents/MacOS/kopuzd` and shares the app’s icon and version.
  The client checks the wire revision before using the connection and waits for the first
  resync before opening links. Settings displays the version of the running daemon. A running daemon stays in use across
  frontend restarts. To switch versions, quit the connected apps and let the idle daemon exit.
- `Subscribe` is the one event stream: `PlayerState`, `Position` (anchor plus the daemon's clock;
  keep one offset and interpolate), `QueueChanged`, `LibraryInvalidated`, `Resync` (re-read
  everything), `Notice`, job progress, `ConfigChanged`, `SourceStatus`, `NetworkStatus`. When it
  ends, reconnect and re-read.

## What it covers

- Home (the library's recents plus the source's own feed), Library (songs table, albums,
  artists, playlists), Favorites, Genres, Radio, Listening stats, and Discover and the source's
  pages (Explore, Charts, Moods and so on) where `SourceCapabilities` says it has them.
- Album, artist, playlist and genre pages, and the source's catalog albums, playlists and artists
  with their shelves, chips, Save and Follow.
- Search with the source's filters, suggestions as you type, its shelves and more results on
  request. The player bar, a full-window Now Playing (Shift-Command-F) with lyrics or the queue,
  and the inspector with Up Next (reorder, remove, clear, shuffle) and synced, romanized lyrics.
- Playlists: create, rename, delete, add from any song's menu or by dropping songs on the sidebar,
  remove from a playlist. Stations from a song, album or playlist. Tag editing where the source
  allows it.
- Settings (Command-comma): updates, library sync, offline mode and the offline cache, output
  device, crossfade, ReplayGain, the equalizer with live preview, lyrics, sources (add with the
  service's own form, sign in, test, edit, remove), integrations, Discord, remote access, Hub
  sync and logging. A setting a managed file, drop-in or environment variable pins shows as locked
  with the file or variable that pins it.
- Daemon notices as a toast, running jobs and offline state under the sidebar, and a first-run
  screen when there is no source yet. Media keys and Now Playing in Control Center come from
  kopuzd itself, so the app does not register them a second time.

- Plugins: install, update and uninstall from the catalog (asking before a plugin goes online),
  their actions in song, album and artist menus and the Controls menu, and their panels on album
  and artist pages and beside Now Playing.
- Downloads: a page for links and searches with the downloader's formats and options, the songs
  the source keeps on this Mac, history, and Download or Save Audio in song and album menus.
- The Hub account in Settings: sign in or create an account (email or Apple, Google, Facebook),
  sync status, the account key and its recovery code, devices. Jam: start or join a room, share
  the invite, see who is in it and its queue, and add songs from any menu.
- Where the source has them: a Folders page, switching between its accounts, playing on its
  external devices, star ratings, likes and dislikes, Don't Recommend, Remove from History,
  artist stations, and an artist's biography and similar artists.

## macOS controls

- Settings → Appearance selects a language and theme. System follows the Mac’s appearance,
  and so does the daemon's untouched default. AMOLED uses pure black. Album Artwork uses the cover for button accents.
  Settings keeps native control colors in every theme. Live Theme reads a flat palette
  or a pywal colors file. You can import, edit, export and share custom themes.
- On supported sources, use the Song and Video switch in Now Playing. The daemon provides
  the audio for both versions. Controls → Stop returns playback to the start.
- Use Jump to Letter in Albums or Artists when the source provides a letter index.
  Songs loads 200 rows per page. Play queues the full library in the selected order.
  Sorting by Rating builds a temporary list of track keys because the daemon only
  exposes ratings through listening statistics. It may take longer on large libraries.
- Settings → Advanced validates new radio registries. Settings → Sources can test a draft
  and browse remote music folders on supported signed-in sources.
- The output button in the player bar and Now Playing shows where the daemon plays and switches
  its output. Under Play On it lists AirPlay and the Cast receivers on the network. AirPlay opens
  the system speaker list for Kopuz alone, so the rest of the Mac's sound stays where it is. While
  music plays on a speaker or receiver the button lights and shows its name.
- The View menu opens a floating Mini Player and a separate Now Playing window.
  Back and Forward navigate the current stack with Command-[ and Command-].
- The Controls menu offers playback speed, a sleep timer and quick controls
  from running integrations. Stop a running job in the sidebar or General settings.
- Import an M3U, M3U8 or CSV file or a public playlist link from File → Import Playlist.
  Server playlists refresh when opened. The album, artist and playlist menus
  offer artwork changes where supported.
- Sources that accept uploads offer file selection and album destinations in
  Settings → Sources. Sources that report storage show available space there.
- The bundle opens [Kopuz links](../../docs/protocol.md) for navigation, search,
  playback, the queue, Jam and source setup. The form only accepts nonsecret
  service options and the display name. After you confirm Add, a username and password
  from the link can fill the separate sign-in form. With both supplied, sign-in starts
  automatically. Use a revocable app password because links can appear in history.

## i18n

Choose a language in Settings → Appearance or follow the Mac’s preferred languages.
The interface, commands, accessibility labels and settings search use the 28 Fluent catalogs
in `apps/common/i18n/locales/`. Changing language updates the interface in place.
Artist names, song titles and other library data come from the daemon.

Add labels to all catalogs and use `fluent` for their display text. Keep stored identifiers
independent of the display language. `LocalizationTests` checks the catalogs separately so
the English fallback cannot hide a missing entry.

## Open questions

- How this relates to the GPUI app on macOS: replace it or sit beside it.
- Whether to share the Rust client through FFI later instead of a second gRPC client.
