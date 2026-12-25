# Kopuz for Qt

A Qt 6 desktop frontend for `kopuzd`, written in QML with a thin Rust layer through
[cxx-qt](https://github.com/KDAB/cxx-qt). KDE/Plasma is the first target, then macOS and Windows.

Like every frontend it talks to the daemon only through the gRPC contract. The Rust side is small:
it connects with the existing `apps/common/client` crate (socket discovery, starting `kopuzd` when
nothing answers, named pipes on Windows), then serves the whole contract to QML as protobuf JSON
on a loopback HTTP endpoint guarded by a random token. QML calls any method by name,
`Api.call("GetTracks", { page: { limit: 50 } }, done)`, and the event stream arrives as JSON on
the `Daemon` singleton. Covers and their Material palettes come from the same endpoint.

Choose a layout in first-run setup or Settings → General. The shared `ui_style`
setting selects Kopuz, Vaxry or Material 3 Expressive. Kopuz places sections
along the top or in a sidebar and uses flat panes and a classic player bar.
Vaxry uses the Kopuz controls with fixed sidebar groups, denser rows and inline
playback controls. Material 3 Expressive uses a navigation rail, rounded panes,
a morphing play button and a wavy seek bar. It can draw its colors from the
playing song's cover.

During setup, Appearance has optional tabs for the theme, interface, sidebar,
Home and player bar. Playback includes library and cache settings, advanced
output and streaming options, sound and lyrics. Continue moves to the next
step from any tab. Changes save as you make them and respect managed settings.
Use **Copy TOML** in the Interface tab to reuse the layout in `qt.toml` or Hjem.

Open **Music → Plugins** to add a source before choosing your library, or
**Services → Plugins** to browse the full marketplace. Select **Set up** on an
installed integration to open its controls in the guide. The marketplace
loads only when you open the tab. You can continue without installing anything.

To reopen setup, go to Settings → General → Run setup again.

## Why cxx-qt and not qtgrpc

Qt ships its own gRPC client, and the first cut of this app used it. It cannot reach `kopuzd`:

- Over a Unix socket, `QGrpcHttp2Channel` sends an empty HTTP/2 `:authority`, and the daemon's
  `h2` server resets every such stream as malformed. Qt has no option to set it.
- It has no transport for Windows named pipes, which is how `kopuzd` listens on Windows.

Going through the Rust client sidesteps both and keeps one client implementation for every
desktop frontend.

## Nix

On Linux, run `nix run github:Kopuz-org/kopuz#kopuz-qt` or install
`inputs.kopuz.packages.${pkgs.system}.kopuz-qt` in your NixOS or Home Manager
configuration. The default package and `#kopuz` still launch GPUI. Both desktop
entries can be installed together and share the same daemon and library.

### Hjem

With [Hjem](https://hjem.feel-co.org/options.html) enabled, add the module
to your NixOS configuration. Replace `alice` with your username.

```nix
{ inputs, ... }:
{
  hjem.extraModules = [ inputs.kopuz.hjemModules.kopuz-qt ];
  hjem.users.alice.programs.kopuz-qt = {
    enable = true;
    settings = {
      navigation.position = "left";
      sidebar = {
        always_visible = true;
        covers = true;
        width = 300;
      };
      home.catalog_order = [ "hero" "dial" "mix" "catalog" ];
      defaults.player.quality = true;
    };
    sharedSettings.ui_style = "Material3";
  };
}
```

The module installs the Qt package when available. Set `package = null;`
to manage configuration alone. `settings` generates `kopuz/qt.toml` in
your XDG configuration directory. To reuse an existing file, set
`settings = builtins.fromTOML (builtins.readFile ./qt.toml);`.
See [Configure Qt with TOML](#configure-qt-with-toml) for the available
options and how to let people change your defaults.

The optional `sharedSettings` generates `kopuz/settings.d/50-hjem.toml`.
It affects every client connected to that daemon. Omit it for a Qt-only
setup. Keep credentials out of both files because they enter the Nix store.

## Building

The app is its own Cargo workspace, outside the root one, like `apps/kopuz`. It needs Qt 6.8 or
newer with Qt Quick, Qt Quick Controls and Qt Widgets, plus Qt Multimedia at run time for music
videos; cxx-qt finds Qt through `qmake6` on `PATH`, or `QMAKE`.

On Linux, build with the matching Qt Gui and Wayland Client private headers
and Wayland development headers for GNOME's window shadow, tiling states
and compositor window menu. On Debian 13 these come from
`qt6-base-private-dev`, `qt6-wayland-private-dev` and `libwayland-dev`.
Without them the integrated header uses a square frame without a shadow.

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
  src/server.rs   the loopback endpoint: /call/<Method>, /art, /palette, /video, /upload
  cpp/app.cpp     the QApplication the window runs on, so the tray works without a native one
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

On top of that: a command palette (Ctrl+K) and every shortcut, multi-select, back and forward,
a mini player, a tray icon, music videos under the daemon's sound, uploads, playlist folders and
pins, theme editing and community themes, and `kopuz://` listen and Jam links on the command line.

For a look at one page without clicking through, pass `--page`, such as `--page library:genres`,
`--page settings:sources` or `--page home,nowplaying`. `style:kopuz`, `style:vaxry` or `style:material` pins a
look, `nav:top` or `nav:left` the navigation, without touching the setting, `setup` or `setup:<step>` opens the setup screen, and `nosetup`
keeps it closed.

## Interface settings

Search in Settings to find controls across categories. Select a result to open its
page and highlight the matching control. On narrow windows, the category selector
moves above the page.

Use Settings → Interface to arrange navigation and Home sections, customize the
player bar and choose where the queue opens. Reset restores the Qt preferences in
that group. Settings shared with other frontends, such as the player bar position,
keep their values.

In Settings → Interface → Sidebar, set Playlists panel to **Sidebar button**
to toggle the list with the button or Ctrl+B, or **Always visible** to keep
the list in the sidebar without a button. With navigation across the top,
the button stays at the side of the window.

In Material 3 Expressive, the menu button expands the navigation rail to show
sources, pinned items and playlists. Open both lyrics and the queue on wide windows.
Drag a panel divider to change its width or double-click it to restore the default.

Settings → Marketplace brings plugins and community themes together. Open
Themes to preview swatches, install and apply a theme, or remove it. In
Settings → General, open Theme Editor to generate colors from a seed, image
or cover. Live Preview shows the draft throughout the window. Import and
export use `.kopuz-theme.json` files.

Choose a theme source in Settings → General for any style. Follow system uses
the Qt palette, accent, light or dark preference, UI font and spacing. Live theme
watches the palette directory and keeps the previous colors during incomplete
writes. If the file cannot be used, the file row explains why. Kopuz themes opens a gallery you can navigate with
the arrow keys and Enter. Album artwork and Album art gradient use the playing
cover. An explicit font family in Settings → Interface overrides a font file.

By default, the window uses Qt decorations on Plasma, an integrated header on
GNOME and no titlebar on supported tiling desktops. Override this in Settings →
Interface. Qt has no standard corner radius hint, so Follow system uses desktop
defaults or the compositor's rounding value on Hyprland for Kopuz. Material
keeps its own shapes. Linux uses the Settings portal for appearance preferences
and GNOME settings, and watches kdeglobals for Plasma accent changes.

### Configure Qt with TOML

Open **Settings → Interface → General → Qt interface configuration** and
select **Copy TOML**. Paste the result into the file shown there, normally
`~/.config/kopuz/qt.toml` on Linux. Built-in values are commented out and
each line lists the accepted values. Keep just the options you want. Check
local paths before sharing your file.

Start with the [example configuration](examples/qt.toml) or try this layout.

```toml
[sidebar]
always_visible = true
width = 300

[home]
order = ["hero", "dial", "mix"]
catalog_order = ["hero", "dial", "mix", "catalog"]
hero_image = "/home/alice/Pictures/banner.jpg"
hero_height = 320

[defaults.appearance]
accent_color = "#9ebcff"
scale = 105
```

Ordinary options lock the corresponding controls. Remove a key to reveal
your previous choice. Use `[defaults.appearance]`, `[defaults.player]` or
another section under `defaults` for starting values that people can change
in the app. Saved preferences take priority over those defaults. Kopuz
never writes to these files.

Kopuz checks the file and then `qt.d/*.toml` in filename order every two
seconds. Later files win within each layer. If a file is invalid, Kopuz
keeps its last valid values and shows the error next to **Copy TOML**.
Set `KOPUZ_QT_CONFIG_PATH` to select another file. For example,
`studio.toml` uses `studio.d/`. The start page takes effect on the next launch.

- Use `home.catalog_order` and `home.catalog_hidden` for sources with discovery
  or catalog pages, including Jellyfin. Other sources use `home.order` and
  `home.hidden`. Ordering a hidden section leaves it hidden. Use `hidden = []`
  or `catalog_hidden = []` to show all available sections.
- Omit `hero_image` to use album artwork. A custom image needs an absolute
  local path. Set `dial_rows` from 1 to 4 to change Quick dial.
- In `[shortcuts]`, quote command IDs, for example
  `"view.lyrics" = ["Ctrl+Shift+L"]`. An empty list clears a binding. The
  shortcuts table is one preference, so a later table replaces the whole map.
- Scope options to a single built-in style under `[styles.kopuz.*]` (alias
  `normal`), `[styles.vaxry.*]` or `[styles.material.*]` (alias `material3`),
  including `[styles.<name>.defaults.*]`. Unified top-level sections apply to
  every style.
- Add discrete selectable styles alongside Kopuz, Vaxry and Material 3
  Expressive under `[styles.<id>]` with optional `name` and
  `base = "kopuz" | "vaxry" | "material"`. Select one from Settings → General,
  Setup → Appearance, or `appearance.style = "<id>"`.
- Shared settings such as language and UI style still live in `settings.toml`.
  The Vaxry style keeps its fixed navigation groups.

### Wallpaper palettes

Select Live theme and choose a file, or let Kopuz look for
`~/.config/kopuz/matugen.json` then `~/.cache/wal/colors.json` on Linux.
A sandbox needs read access to the chosen directory and, for symlinks,
the target directory. Use a pywal file directly,
or run `matugen image wallpaper.png --json hex > ~/.config/kopuz/matugen.json`.
Material uses the dump's light or dark roles according to Appearance. Kopuz maps
those roles to its theme colors. Both also accept flat templates, for example
`~/.config/matugen/templates/kopuz.json`:

```json
{
  "surface": "{{colors.surface.default.hex}}",
  "on_surface": "{{colors.on_surface.default.hex}}",
  "surface_container": "{{colors.surface_container.default.hex}}",
  "primary": "{{colors.primary.default.hex}}",
  "on_primary": "{{colors.on_primary.default.hex}}",
  "tertiary": "{{colors.tertiary.default.hex}}"
}
```

Register the file in `~/.config/matugen/config.toml`:

```toml
[templates.kopuz]
input_path = "~/.config/matugen/templates/kopuz.json"
output_path = "~/.config/kopuz/matugen.json"
```

The Qt layout lives in the daemon's `qt` frontend preferences. Changing it leaves the
GPUI layout intact. Home remembers separate shelf orders for library and catalog sources.
Choose Customize Home to reorder or hide shelves, resize the featured album, or
switch Listen now between cards and rows.

Run `just qt test` from the repository root for the offscreen suite and Rust tests,
including the HTTP bridge against an isolated daemon. It builds a release daemon
unless `KOPUZ_TEST_DAEMON` names an existing executable. Linux builds exercise the
Qt 6.8 baseline. The macOS artifact and test job use Qt 6.10.3 for the extended
titlebar flags added in 6.9.

Run `./tests/run-qml.sh` from `apps/qt` with Qt Quick Test, `qmltestrunner`,
`qmake6` (or `QMAKE`) and `make`. The wheel test builds a small Qt event sender
in `target/wheel-test` to exercise trackpad momentum and mouse wheels. The tests use an offscreen window and a stand-in
for the daemon, so they can exercise settings and queue edits without changing playback.
With a display available, run `QSG_RHI_BACKEND=opengl ./tests/run-qml.sh` to
include the blur mask rendering test.

## i18n

Strings resolve through `apps/common/i18n` (Fluent, 28 locales, `en.ftl` the baseline), the same
crate the other desktop frontends use. The daemon also sends `Text` values that are either a key or
a literal. Use `Api.t("key", { count: number })` for QML labels and `Api.text(value)`
for daemon text. The bridge passes numbers to Fluent for plural selection and refreshes
bindings when the language changes. Only Qt's built-in actions use the source-text
translator. Run `cargo test localization` to check QML keys and page labels.

## Open questions

- Whether this replaces the GPUI app on Linux or sits beside it.
- Packaging: a nix dev shell (`nix develop .#qt`), the Flatpak, and wiring it into
  `scripts/pin-frontend.sh` like the other frontends.
