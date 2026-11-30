<!--markdownlint-disable MD013 MD033 MD041 -->
<div align="center">
  <img src="data/banner.png" alt="Kopuz Logo" height="300"/>
  <h1>Kopuz</h1>
  <p>
    Kopuz is a modern, lightweight, music player application built with Rust
    and the Dioxus framework. It provides a clean and responsive interface
    for managing and enjoying your local music collection.
  </p>
  <p><a href="https://kopuz.moe">kopuz.moe</a></p>
  <a href="https://discord.gg/K6Bmzw2E4M">
    <img src="https://img.shields.io/badge/Discord-5865F2?style=flat&logo=discord&logoColor=white" alt="Discord">
  </a>
  <img src="https://img.shields.io/badge/Rust-000000?style=flat&logo=rust&logoColor=white" alt="Rust">
  <img src="https://github.com/Kopuz-org/kopuz/actions/workflows/build.yml/badge.svg" alt="Build">
  <img src="https://github.com/user-attachments/assets/4af320bb-4653-4bc0-b3ed-1afcf29db8ec" alt="Kopuz">

<br/>
  <br/>
  <p>
    <a href="https://flathub.org/apps/moe.kopuz.kopuz">
      <img src="https://dl.flathub.org/assets/badges/flathub-badge-en.svg" alt="Download on Flathub" height="60" align="middle">
    </a>
    <a href="https://play.google.com/store/apps/details?id=moe.kopuz.kopuz">
      <img src="https://play.google.com/intl/en_us/badges/static/images/badges/en_badge_web_generic.png" alt="Get it on Google Play" height="88" align="middle">
    </a>
  </p>

<br/>
  <br/>
  <p>
    <b>English</b> | <a href="docs/README-TR.md">Türkçe</a> | <a href="docs/README-PT-PT.md">Português de Portugal</a> | <a href="docs/README-ML.md">മലയാളം</a>
  </p>
</div>

## About the Name

The _kopuz_ is an ancient Turkic string instrument and is often considered the
ancestor of many Central Asian lutes. It was traditionally used by bards and
shamans.

The Kyrgyz _komuz_ is not the same instrument, but likely a descendant of the
_kopuz_. The Kazakh _kobyz_ is also related, though it is bowed rather than
plucked. In contrast, the Tuvan/Yakut _xomus_ (jaw harp) is unrelated, despite
the similar name.

In Turkic legend, the _kopuz_ is linked to Dede Korkut, a legendary bard, though
this is mythological rather than historical.

## Overview

Kopuz allows you to scan your local directories for audio files, stream from
your Jellyfin or Subsonic (Navidrome, etc.) server, or connect **YouTube
Music**, **SoundCloud**, or **Spotify** as a streaming backend, automatically
organizing everything into a browsable library. You can navigate by artists,
albums, genres, or explore your custom playlists. The application is built for
performance and desktop integration, utilizing the power of Rust.

Library, playlists, favorites, and settings are stored in a local **SQLite**
database (`kopuz.db`); the UI reads it live so changes show up immediately. Each
media source carries its own credentials and its own favorites.

The player itself is a daemon, `kopuzd`: it owns the library, the audio engine,
the media sources and their credentials, and everything that touches the system.
Both apps are clients of it, and so is anything else you write. The contract is
one gRPC schema on a local socket, documented in [docs/api.md](docs/api.md). An
app starts its own `kopuzd` when none is running. Use [`kopuzctl`](docs/cli.md)
to control playback, configure sources, and start library jobs from a terminal
or script. Other apps and web pages can open a page, a search or a track in
Kopuz with a [`kopuz://` link](docs/protocol.md).

## Features

[jellyfin-plugin-listenbrainz]: https://github.com/lyarenei/jellyfin-plugin-listenbrainz

- **Theming**: Includes dynamic theming support to customize the visual
  appearance. You can also build your own custom theme from scratch with full
  color variable control.
- **Native Integration**: Integrates with system media controls on Linux
  (MPRIS), macOS (Now Playing / Remote Command Center), and Windows (System
  Media Transport Controls).
- **Android Auto**: Browse your recently played tracks, albums, artists and
  playlists on the car screen, or ask for music by voice ("play X on Kopuz").
- **Mini-Player**: A compact player overlay you can toggle from the bottom bar
  for a smaller now-playing view.
- **Minimize to Tray**: Optionally close to a system tray icon instead of
  quitting, so playback keeps running in the background. Toggle in **Settings**.
  Requires the appindicator library on Linux (see Installation notes).
- **Discord RPC**: Embedded RPC included!!!
- **Multiple Backends**: Stream from your Jellyfin or Subsonic-compatible server
  (Navidrome works great), connect YouTube Music, SoundCloud, or Spotify, or
  just point it at a local folder. Mix and match as you like. Every source is
  exposed through one unified `MediaSource` layer, and the UI adapts to each
  source's capabilities (search, downloads, radio, discover, favorites sync,
  etc.) rather than hardcoding per-service behavior.
- **Clippsly Listener**: Add Clippsly in source settings, then sign in with your
  username and an App Password created at [clippsly.app](https://clippsly.app).
  Browse and stream your locker, download tracks, and upload audio files from
  the active source's settings card. The card shows your account's storage
  usage; quotas and any free allowance are managed by Clippsly. Uploads refresh
  the library after the batch finishes. Remote playlists are not yet supported.
- **YouTube Music**: Full streaming backend with a Spotify-style **Discover**
  page (recommended songs, playlists, albums, artists, and moods), rich **artist
  profiles** (banner, top songs, albums, singles, related artists),
  album/playlist browsing, and **mix radio** ("start radio" from any track).
  Sign in with your account for your library, Liked Music, and playlists - or
  run it **anonymously** (no sign-in) for browse, search, and playback of public
  tracks. See [YouTube Music Setup](#youtube-music-setup).
- **SoundCloud**: Streaming backend with search, track playback (progressive MP3
  and Go+ AAC/HLS), your **Liked tracks** as favorites, read-only playlists, and
  like/unlike. Added via a one-time browser sign-in in an isolated profile. See
  [SoundCloud Setup](#soundcloud-setup).
- **Spotify**: Your saved tracks, albums, and playlists, a **Discover** page,
  search, and scrobbling, with playback through Spotify's official Web Playback
  SDK or any **Spotify Connect** device you own. Needs Premium and a one-time
  app setup. See [Spotify Setup](#spotify-setup).
- **SMB / NAS**: Add an SMB 2/3 share or subfolder as a music library, with
  embedded tags, cover art, and seekable playback without mounting the share.
  See [SMB setup and validation](docs/smb.md).
- **Lyrics Support**: Enjoy real-time synced and plain lyrics, complete with
  auto-scrolling to follow along with your music.
- **Favorites**: Star tracks locally or sync favorites with your
  Jellyfin/Subsonic server.
- **Playlists**: Create and manage your own playlists, add individual tracks or
  whole albums at once, and sync playlists to your server.
- **Genre Browsing**: Browse your library by genre for both local and server
  music.
- **File-Type Badges**: Local tracks show a small format badge (MP3, FLAC, WAV,
  etc.) in track rows so you can see the source format at a glance.
- **Search**: Search across artists, albums, and tracks with real-time results,
  plus a **quick search** overlay you can pop open from anywhere to jump
  straight to what you're looking for.
- **Custom UI Fonts**: Bring your own font for the interface and make Kopuz look
  the way you want.
- **Listening Logs**: Tracks play counts locally so you can see what you
  actually listen to most.
- **Scrobbling**: Scrobble to ListenBrainz. For Jellyfin users,
  [jellyfin-plugin-listenbrainz] is recommended if you use multiple clients.
- **Language Support**: UI available in Arabic, Brazilian Portuguese, Dutch,
  English, European Portuguese, Filipino, French, German, Greek, Hebrew,
  Hungarian, Indonesian, Italian, Japanese, Korean, Malayalam, Polish, Romanian,
  Russian, Simplified Chinese, Spanish, Swedish, Tamil, Toki Pona, Turkish,
  Ukrainian, Vietnamese, and Sitelen Pona with a streamlined experience for
  adding new languages.
- **High Performance**: Heavy background processing and an optimized library
  scanner ensure the app opens instantly, runs smoothly, and skips previously
  indexed files quickly.
- **Auto-Cleanup**: Automatically removes missing or deleted tracks from your
  library when rescanning.
- **Smooth Navigation**: Enjoy a polished interface where scroll positions reset
  properly as you browse different views and pages.
- **Reduce Animations**: Accessibility setting to tone down motion effects if
  you prefer a calmer UI.
- **Equalizer**: Built-in 10-band equalizer with presets and custom settings to
  fine-tune your sound.
- **Crossfade**: Blend track transitions for smoother automatic playback between
  songs on native desktop builds. Browser playback currently uses normal track
  switching.
- **Channel Mode**: Switch between `Stereo`, `Mono`, `Left only`, `Right only`,
  and `Swap L/R` output modes.
- **YouTube Downloads**: Paste a YouTube or YouTube Music link to a song, a
  playlist or an album and Kopuz downloads it through its own YouTube client,
  using your YouTube Music session for Premium quality when you are signed in.
  Files are tagged with title, artist, album and cover art, filed into album
  folders, and picked up by the next library scan. Best Audio keeps the stream
  exactly as YouTube serves it and needs nothing installed; converting to MP3,
  FLAC or WAV needs `ffmpeg`, which is also used to give Opus streams an Ogg
  container that can carry tags.
- **Metadata Settings**: A dedicated Metadata section in Settings lets you
  control how artist images are sourced. Choose between **Album Cover** (uses
  the first album artwork as the artist photo, default) or **Artist Photo**
  (fetches actual artist images directly from your Jellyfin or Subsonic server).
  When switching to Artist Photo mode, images are fetched from the server in the
  background as soon as you open the Artists page. If an artist has no dedicated
  photo on your server, their first album cover is used as a fallback so nothing
  ever shows blank.

## Installation

Every desktop release has two apps. **Kopuz** is the native GPUI app; its
packages also install `kopuzd`, the music daemon it starts and talks to, and
`kopuzctl`. **Kopuz Legacy** is the previous Dioxus interface; it runs on the
same `kopuzd`, which its AppImage, macOS app, Windows installer and Flatpak
carry and its `.deb`, `.rpm` and AUR package take from the Kopuz package. Both
read the same library and settings. On the
[releases page](https://github.com/Kopuz-org/kopuz/releases) Kopuz is
`Kopuz_<version>_…` / `kopuz_<version>-1_amd64.deb`, and Kopuz Legacy is
`Kopuz-Legacy-<version>-…` / `kopuz-legacy_<version>_amd64.deb`. Android ships
the GPUI app, still named Kopuz.

### Cargo (crates.io)

The crates.io package is the old 0.16.0 and releases do not update it, so prefer
any other method here. To install it anyway:

```bash
cargo install --locked kopuz
```

### NixOS / Nix

**Run directly without installing:**

```bash
nix run github:temidaradev/kopuz
```

On Linux that is Kopuz with `kopuzd`; `github:temidaradev/kopuz#kopuz-legacy` is
Kopuz Legacy, which is also the default on macOS.

**Install to your profile:**

```bash
nix profile add github:temidaradev/kopuz
```

**On NixOS, using the flake:**

> [!TIP]
> This is recommended over `nix profile` as it installs Kopuz as a proper system
> app with icon & `.desktop` entry.

Add Kopuz to your `flake.nix` inputs:

```nix
{
  inputs.kopuz.url = "github:temidaradev/kopuz";
}
```

Then pass it through to your system config and add the Cachix substituter so it
downloads the pre-built binary instead of compiling:

```nix
{
  nix.settings = {
    substituters      = ["https://kopuz.cachix.org" ];
    trusted-public-keys = ["kopuz.cachix.org-1:J2X3AnAYhKTJW5S3aCLoA1ckonQXVNZMQvhZA0YAufw="];
  };
}
```

Then install the package:

```nix
{pkgs, kopuz, ...}: let
  kopuzPkg = kopuz.packages.${pkgs.stdenv.hostPlatform.system}.default

in {
  environment.systemPackages = [kopuzPkg];
}
```

#### Declarative configuration (hjem)

Kopuz reads its settings from `~/.config/kopuz/settings.toml`, so you can manage
them declaratively by linking that file with
[hjem](https://github.com/feel-co/hjem):

```nix
{
  hjem.users.alice.files.".config/kopuz/settings.toml".source =
    (pkgs.formats.toml {}).generate "kopuz-settings.toml" {
      theme = "gruvbox";
      language = "en";
      crossfade_seconds = 3;
      equalizer.enabled = true;
    };
}
```

Or inline, without the `pkgs.formats` helper:

```nix
{
  hjem.users.alice.files.".config/kopuz/settings.toml".text = ''
    theme = "gruvbox"
    language = "en"
    crossfade_seconds = 3

    [equalizer]
    enabled = true
  '';
}
```

hjem links the file out of the Nix store, and Kopuz detects that it is immutable
(a store symlink or read-only) and never writes to it. If Kopuz has already run
once, remove the `settings.toml` it wrote (or turn on hjem's clobber option) so
activation can replace it with the link. Keys you set there always win and show
up grayed out in the settings UI; everything you leave out remains freely
changeable in-app (runtime state keeps persisting in `kopuz.db`).

To try config changes without a rebuild, use either of the ad-hoc override
layers, both of which out-rank `settings.toml`:

- **Drop-ins:** any `*.toml` in `~/.config/kopuz/settings.d/`, applied in
  lexicographic order.
- **Environment variables:** `KOPUZ_CONFIG_<FIELD>=value`, e.g.
  `KOPUZ_CONFIG_THEME=nord kopuz`. Field names match `settings.toml` keys
  uppercased; nest tables with `__` (`KOPUZ_CONFIG_EQUALIZER__ENABLED=true`).
  Values are parsed as TOML (`3`, `true`, `["/a", "/b"]`), falling back to plain
  strings.

`KOPUZ_CONFIG_PATH` relocates the settings file itself.

### Audio CDs

Desktop Kopuz can play physical audio CDs and rip them to lossless FLAC through
[libcdio and libcdio-paranoia](https://libcdio.github.io/). Drive access happens
on the computer running the daemon, including when controlling it remotely.

1. Install the optional CD libraries and **ffmpeg** (needed for FLAC ripping).
   The Linux Nix development shell and package include them. On macOS,
   `brew install libcdio-paranoia ffmpeg` supplies the
   [Homebrew libraries](https://formulae.brew.sh/formula/libcdio-paranoia). On
   Windows, install the native libraries from
   [MSYS2 UCRT64](https://packages.msys2.org/packages/mingw-w64-ucrt-x86_64-libcdio-paranoia)
   and put its `bin` directory on `PATH`, or place the matching DLLs and their
   dependencies beside Kopuz. Other Linux packages need the distribution's
   libcdio and libcdio-paranoia runtime packages and permission to read the
   drive.
2. Insert an audio CD. Kopuz detects it and asks whether to switch to it and
   start listening. **Not now** keeps your current music playing; the disc
   remains available in the source switcher until it is removed.
3. The CD is temporary: it is never saved as a configured source. Removing an
   active CD restores your previous source with playback stopped. No filesystem
   mount or manual sync is needed.
4. Open the disc's album and choose **Rip to FLAC**. Enter an absolute output
   folder on the daemon host. Playback stops while ripping. Completed files use
   disc-specific names, carry track tags, and can be added to a local folder
   library. Existing files are skipped; cancellation keeps completed tracks and
   removes partial output.

Playback reads ahead on a dedicated worker, keeping up to 30 seconds of PCM in
memory to absorb brief drive stalls. Starts and seeks use a short reserve; an
underrun refills five seconds before resuming. Switching tracks reuses the
initialized reader after verifying the inserted disc. Longer stalls or damaged
discs can still interrupt playback. CD tracks do not crossfade, so simultaneous
readers do not compete for the optical head.

Kopuz looks up the disc’s table of contents in MusicBrainz in the background.
Recognized discs show album, artist, and track names, plus available front-cover
art from the
[Cover Art Archive](https://musicbrainz.org/doc/Cover_Art_Archive/API). FLAC
rips include those tags, MusicBrainz identifiers, and embedded cover art.
Artwork is cached; a missing cover does not stop playback or ripping. Offline,
unknown, or conflicting matches keep numbered titles without blocking playback.
CD-Text, drive-offset calibration, and AccurateRip verification are not
implemented. Data tracks are excluded. Four-channel and pre-emphasized audio
tracks return an unsupported error. The reader uses bounded paranoia correction
and fails on unrecoverable sectors instead of silently filling them.

### Homebrew (macOS)

Apple Silicon only. The cask lives in our tap:

```bash
brew install --cask kopuz-org/tap/kopuz
```

The build is signed ad-hoc rather than notarized, so Gatekeeper blocks the first
launch. Install with `--no-quarantine`, or clear the flag afterwards as
described in the [macOS](#macos) section:

```bash
brew install --cask --no-quarantine kopuz-org/tap/kopuz
```

### AUR (Arch Linux)

Install from the AUR using your preferred helper:

```bash
yay -S kopuz
# or
paru -S kopuz
```

Every release updates these on its own:

| Package             | What you get                                       |
| ------------------- | -------------------------------------------------- |
| `kopuz`             | Kopuz with `kopuzd`, built from the release source |
| `kopuz-bin`         | The same, from the release's prebuilt `.deb`       |
| `kopuz-legacy`      | Kopuz Legacy, built from source                    |
| `kopuz-nightly`     | Kopuz Nightly, built from the latest nightly tag   |
| `kopuz-nightly-bin` | Kopuz Nightly, from the nightly's prebuilt `.deb`  |

### Flatpak (Recommended)

Kopuz is on Flathub. You can also install it from our own Flatpak repository, or
build it yourself from source.

#### Option 1: Install from Flathub (recommended)

```bash
flatpak install flathub moe.kopuz.kopuz
```

#### Option 2: Install pre-built from our repository

```bash
flatpak install --user --or-update \
    https://kopuz-org.github.io/kopuz-flatpak/moe.kopuz.kopuz.flatpakref
```

#### Option 3: Build from source manifest

##### Requirements

Make sure you have Rust and the Dioxus CLI installed. We recommend installing
`dioxus-cli` through your distro's package manager when available. If it's not
packaged for your distro, you can install it via Cargo as a fallback:

```bash
cargo install --locked dioxus-cli
```

Then build and install Kopuz:

```bash
git clone https://github.com/temidaradev/kopuz
cd kopuz
git submodule update --init --recursive
git submodule update --remote packaging/flatpak
flatpak-builder --user --install --force-clean \
  build-dir packaging/flatpak/moe.kopuz.kopuz.json
flatpak run moe.kopuz.kopuz
```

You can also click on the file and open it with an app provider, for example KDE
Discover.

### AppImage

> [!IMPORTANT]
> The Kopuz Legacy AppImage requires `webkit2gtk-4.1` and `gtk3` installed on
> your system. Those dependencies are **not** bundled. The system tray icon
> additionally needs the **appindicator** library (e.g.
> `libayatana-appindicator`); without it Kopuz runs fine but shows no tray icon.
>
> On most distros with a modern desktop environment, these are already present.
> You will need to install them manually if they are not yet installed.

On Arch-based distros, if the AppImage crashes with a `WebKitNetworkProcess`
error, either run it with:

```bash
LD_LIBRARY_PATH=/usr/lib ./Kopuz-Legacy-*.AppImage
```

Or create symlinks once (requires sudo):

```bash
sudo mkdir -p /usr/libexec/webkit2gtk-4.1
sudo ln -s /usr/lib/webkit2gtk-4.1/WebKitNetworkProcess /usr/libexec/webkit2gtk-4.1/
sudo ln -s /usr/lib/webkit2gtk-4.1/WebKitWebProcess /usr/libexec/webkit2gtk-4.1/
sudo ln -s /usr/lib/webkit2gtk-4.1/WebKitGPUProcess /usr/libexec/webkit2gtk-4.1/
```

### Android

Install from
[Google Play](https://play.google.com/store/apps/details?id=moe.kopuz.kopuz), or
grab `kopuz-<version>-arm64-v8a.apk` from the
[releases page](https://github.com/Kopuz-org/kopuz/releases) and install it.
Only 64-bit ARM devices are supported (Android 7.0 / API 24 and newer). The APK
is signed with the project release key, so an install from a different source
has to be uninstalled first.

To build one yourself you need the Android SDK (build-tools + platform 34) and
NDK, with `ANDROID_HOME` and `ANDROID_NDK_HOME` exported:

```bash
apps/kopuz/mobile/scripts/build-apk.sh --app kopuz --release
adb install -r apps/kopuz/mobile/build/kopuz-gpui-app.apk
```

The script signs the APK with the release key when these are exported, and with
a throwaway debug key otherwise:

| Variable                          | Meaning                                       |
| --------------------------------- | --------------------------------------------- |
| `KOPUZ_ANDROID_KEYSTORE`          | path to the JKS/PKCS12 keystore               |
| `KOPUZ_ANDROID_KEYSTORE_PASSWORD` | store password                                |
| `KOPUZ_ANDROID_KEY_ALIAS`         | key alias inside the store                    |
| `KOPUZ_ANDROID_KEY_PASSWORD`      | key password (defaults to the store password) |

CI reads the same values from the repository secrets: `ANDROID_KEYSTORE_BASE64`
(the keystore, base64-encoded), `ANDROID_KEYSTORE_PASSWORD` and
`ANDROID_KEY_ALIAS` are required, while `ANDROID_KEY_PASSWORD` is optional and,
when set, overrides the default derived from `ANDROID_KEYSTORE_PASSWORD`. A
tagged build fails outright if a required one is missing, so a release can never
ship unsigned; validation runs on branches and forks build an unsigned APK
instead.

The Android `versionCode` is derived from the crate version as
`major * 10000 + minor * 100 + patch`, so bumping `version` in `Cargo.toml` is
all an update needs. Minor and patch have to stay below 100: past that the
fields would collide, and the build stops rather than emit a duplicate code.

`packaging/fdroid/moe.kopuz.kopuz.yml` is the build recipe to submit to
[fdroiddata](https://gitlab.com/fdroid/fdroiddata); F-Droid builds from source
and signs with its own key, so its APKs and the GitHub ones are not
interchangeable. Its builds stop at 0.67.0, the legacy app; the GPUI app needs a
recipe of its own before F-Droid can build it, so new tags are not added to it
automatically.

### Build from Source

#### Dependencies

**Using Nix**

> [!TIP]
> [Nix](https://nixos.org) is the primary means of development for Kopuz, and it
> is the recommended method for getting build dependencies in a pure,
> reproducible environment consistent across systems.

```bash
# Using Nix3 CLI
nix develop
```

If you are a [Direnv](https://direnv.net) user, use the provided `.envrc`:

```bash
# Using Direnv
direnv allow
```

Direnv is recommended if you want to keep using your usershell within the
development environment.

> [!NOTE]
> The system tray icon (used by **minimize to tray**) requires the
> **appindicator** library at runtime. It is included in the package
> dependencies below. Without it the tray icon simply won't appear and closing
> the window quits the app instead of hiding it - Kopuz still runs normally. The
> Nix dev shell already provides it.

**Arch Linux Based Systems**

```bash
sudo pacman -S rust cargo dioxus-cli base-devel cmake pkgconf opus alsa-lib xdotool webkit2gtk-4.1 gtk3 libsoup3 openssl libayatana-appindicator
```

**Debian Based Systems**

```bash
sudo apt install rustc cargo build-essential cmake pkg-config libopus-dev libasound2-dev libxdo-dev libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libssl-dev libayatana-appindicator3-1
cargo install dioxus-cli
```

**Fedora Based Systems**

```bash
sudo dnf groupinstall "Development Tools" "Development Libraries"
sudo dnf install rust cargo cmake pkgconf-pkg-config opus-devel alsa-lib-devel libxdo-devel webkit2gtk4.1-devel gtk3-devel libsoup3-devel openssl-devel libayatana-appindicator-gtk3
cargo install --locked dioxus-cli
```

**openSUSE Based Systems**

```bash
sudo zypper install rust cargo cmake pkg-config libopus-devel alsa-devel xdotool webkit2gtk3-soup2-devel gtk3-devel libsoup3-devel libopenssl-devel libayatana-appindicator3-1
cargo install --locked dioxus-cli
```

#### Repositories and releases

Kopuz lives in three repositories:

| Repository                                                | What it holds                                                                           |
| --------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| [kopuz](https://github.com/Kopuz-org/kopuz)               | `kopuzd`, `kopuzctl`, the shared crates both apps build against, packaging and releases |
| [kopuz-gpui](https://github.com/Kopuz-org/kopuz-gpui)     | The GPUI app, desktop and Android, as the `apps/kopuz` submodule                        |
| [kopuz-legacy](https://github.com/Kopuz-org/kopuz-legacy) | The Dioxus app, as the `apps/legacy` submodule                                          |

A change to an app is a pull request in its own repository, built and checked
there against kopuz `master`. It ships once kopuz's submodule points at it:
commit the new submodule commit in kopuz.

Kopuz has one version, the one in this repository's `Cargo.toml`. The apps say
`0.0.0` and never carry their own. A tag on kopuz builds and publishes every
package, as before: `scripts/pin-frontend.sh` builds each app against the tagged
kopuz and stamps its version into it, and the release attaches a source tarball
with the submodules, which the AUR source packages and the Nix packages build
from.

#### Developing Kopuz

Clone the repository with its submodules and start the legacy app on a debug
daemon of its own:

```bash
git clone --recurse-submodules https://github.com/Kopuz-org/kopuz
cd kopuz
(cd apps/legacy && npm ci)
just serve
```

After a pull that moves a submodule, run
`git submodule update --init
--recursive`. `just gpui run` builds and starts the
GPUI app the same way, and `just daemon` runs the headless daemon. Inside an
app's own checkout, its `justfile` finds kopuz beside it (or in `KOPUZ_DIR`) and
builds against it.

Debug builds use a separate `kopuz-debug.db`. Set `KOPUZ_DB_PATH` to override
its location.

Build release packages with `just build`. Cargo manifests and `Cargo.lock` are
the dependency source of truth for all workspace crates; each app has its own
`Cargo.lock` in its repository.

Run tests, lint both build profiles, and check formatting:

```bash
SQLX_OFFLINE=true cargo test --workspace --locked
SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
SQLX_OFFLINE=true cargo clippy --workspace --all-targets --release -- -D warnings
cargo fmt --all -- --check
```

Tailwind output is committed because Dioxus consumes it as an application asset.
Regenerate it whenever UI classes change:

```bash
cd apps/legacy
npm ci
just tailwind
```

Dioxus also bundles the legacy app's desktop installers with `just build`.

### macOS

**Quarantine note:** If you downloaded a `.dmg` instead, macOS may block it. Run
once to clear the quarantine flag:

```bash
xattr -d com.apple.quarantine /Applications/Kopuz.app
```

### Where does Kopuz keep its files?

Your scanned library, playlists, favorites, and runtime state live in a single
**SQLite** database, `kopuz.db`, in the config directory. Settings are mirrored
to a human-editable `settings.toml` next to it. Hand-edits (and hjem-managed
values, see the hjem section above) apply on the next launch. Album art and
downloaded tracks stay on disk in the cache directory. (Debug builds use a
separate `kopuz-debug.db` and `settings-debug.toml` so `dx serve` never touches
your real data. You can override the DB location with the `KOPUZ_DB_PATH` env
var and the settings file with `KOPUZ_CONFIG_PATH`.)

On **macOS**:

- `~/Library/Application Support/moe.kopuz.kopuz/settings.toml` - settings
- `~/Library/Application Support/moe.kopuz.kopuz/kopuz.db` - library, playlists,
  favorites, runtime state
- `~/Library/Caches/moe.kopuz.kopuz/covers/` - cached album art
- `~/Library/Caches/moe.kopuz.kopuz/offline_tracks/` - downloaded tracks

On **Linux** (XDG spec):

- `~/.config/kopuz/settings.toml` - settings
- `~/.config/kopuz/kopuz.db` - library, playlists, favorites, runtime state
- `~/.cache/kopuz/covers/` - cached album art
- `~/.cache/kopuz/offline_tracks/` - downloaded tracks

On **Windows** (AppData):

- `%APPDATA%\kopuz\kopuz\config\settings.toml` - settings
- `%APPDATA%\kopuz\kopuz\config\kopuz.db` - library, playlists, favorites,
  runtime state
- `%LOCALAPPDATA%\kopuz\kopuz\cache\covers\` - cached album art
- `%LOCALAPPDATA%\kopuz\kopuz\cache\offline_tracks\` - downloaded tracks

> [!NOTE]
> Upgrading from an older version? On first launch Kopuz imports your existing
> `library.json` and `playlists.json` into `kopuz.db`, leaving `*.json.bak`
> backups behind. The old JSON files are no longer read after that.

If covers aren't showing or the library looks off, just delete the cache folder
and hit rescan.

## YouTube Music Setup

Kopuz can use YouTube Music as a streaming backend. Add it from **Settings →
Media servers → Add → YouTube Music**.

### Choosing a mode

The setup dialog offers two methods:

- **Sign in with a browser** - kopuz opens the Google sign-in page in an
  **isolated browser profile** (a fresh, separate session; your normal browsing
  is never touched), waits for you to log in, and extracts the session cookies.
  By default it uses your **system default browser**; pick a specific one
  (Firefox, Chrome, Chromium, Brave, Edge, Vivaldi, Helium, LibreWolf, Zen, or
  Floorp) if you would rather. This unlocks your **library, Liked Music,
  playlists, and followed artists**.

- **Continue without signing in (anonymous)** - no sign-in, no cookies. You can
  **browse, search, open artist/album/playlist pages, start mix radio, and play
  public tracks**. Liked Music, library playlists, and following/liking are
  disabled (those views show a "sign in to enable" prompt). Music Premium-only
  tracks can't be played anonymously.

### Premium tracks

A signed-in Music Premium account gets its higher-quality streams through
Kopuz's own YouTube client, for playback and downloads alike. Anonymous mode
can't play Premium-only content at all.

## SoundCloud Setup

Kopuz can use SoundCloud as a streaming backend. Add it from **Settings → Media
servers → Add → SoundCloud**.

There's no URL or password to type. Kopuz opens `soundcloud.com/signin` in an
**isolated browser profile** (a fresh, separate session; your normal browsing is
never touched), waits for you to log in, and pulls the session's `oauth_token`.
By default it uses your **system default browser**; pick a specific one
(Firefox, Chrome, Chromium, Brave, Edge, Vivaldi, Helium, LibreWolf, Zen, or
Floorp) if you would rather.

Once signed in you get search, track playback (progressive MP3 plus Go+ AAC/HLS
streams), your **Liked tracks** as favorites, read-only access to your
playlists, and like/unlike. Removing the source cleans up its isolated profile.

## Spotify Setup

Spotify works differently from every other backend in Kopuz, so it needs a bit
of one-time setup. Kopuz talks to the official Web API for your library, and the
audio itself is played by Spotify's official Web Playback SDK running in a
browser on your machine. Kopuz drives that player and shows everything in its
own UI, but it never touches the audio stream, and it never asks for your
password.

### Before you start

You need three things:

- **Spotify Premium.** The Web Playback SDK refuses to stream on free accounts.
  Browsing your library still works without Premium, playback does not.
- **Your own Spotify client.** Kopuz does not ship a Client ID, you create one
  in about two minutes and paste it in.
- **A supported browser installed.** Chrome, Edge, Brave, Chromium, Vivaldi,
  Helium or Safari on macOS. Firefox is not usable here: the SDK has a
  long-standing bug in Firefox where playback dies a few seconds in, so Kopuz
  will not pick it.

  > [!NOTE]
  > To use the Spotify backend with Helium, you need to place the Widevine files
  > in the correct location. See
  > [here](https://github.com/imputnet/helium/issues/116#issuecomment-3668370766)
  > for more information. On NixOS using
  > [hjem](https://github.com/feel-co/hjem), this can be done by adding
  >
  > ```nix
  > hjem.users.your-username = {
  >   xdg.config.files."net.imput.helium/WidevineCdm/latest-component-updated-widevine-cdm".text = ''
  >     {"Path":"${pkgs.widevine-cdm}/share/google/chrome/WidevineCdm"}
  >   '';
  > };
  > ```
  >
  > to your configuration.

### 1. Create your Spotify app

1. Open
   [developer.spotify.com/dashboard](https://developer.spotify.com/dashboard)
   and log in with the account you want to listen with.
2. Click **Create app**. Name and description can be anything, they are only
   shown to you.
3. In **Redirect URIs**, add exactly this, no trailing slash:

   ```text
   http://127.0.0.1:8898/callback
   ```

   Spotify compares this string character by character, so a typo here is the
   single most common reason sign-in fails.

4. Under **Which API/SDKs are you planning to use?**, tick both **Web API** and
   **Web Playback SDK**.
5. Save, then open the app's **Settings** and copy the **Client ID**. You never
   need the Client Secret, Kopuz uses PKCE instead.
6. Go to the app's **User Management** and add the display name and email of
   every Spotify account that will sign in, including your own.

> [!IMPORTANT]
> A freshly created app is in Spotify's **Development Mode**. That means at most
> five listed users can sign in, the app owner needs Premium, and some API
> surfaces are restricted (see [What Spotify limits](#what-spotify-limits)
> below). This is Spotify's policy, not a Kopuz limitation.

### 2. Add the source in Kopuz

Go to **Settings → Media servers → Add → Spotify**, paste your Client ID into
the **Spotify Client ID** field, and save.

Kopuz opens Spotify's consent page in your default browser. Approve it, and the
redirect comes back to a small listener Kopuz runs on `127.0.0.1:8898` just for
those few seconds. Make sure nothing else is sitting on port 8898 while you sign
in. After that the source is ready, and Kopuz refreshes the token on its own
from then on.

### 3. Playing music

There are two places your music can come out, and you can switch between them
whenever you like.

**The in-app player (default).** The first time you hit play, Kopuz opens a
small player tab in a supported browser. That tab is doing the actual playing,
because DRM playback only works in a real browser. Leave it open in the
background and forget about it. Everything is still controlled from Kopuz:
play/pause, seek, volume, next/previous, your queue, and your system media keys.
The tab closes itself when you quit Kopuz.

Browsers block sound until you interact with a page, so if the very first track
sits there doing nothing, click once anywhere in that tab. Kopuz waits for that
and then starts the track.

**A Spotify Connect device.** The device button in the bottom bar lists whatever
Spotify Connect targets you have around: your phone, the desktop app, a speaker,
a TV. Pick one and Kopuz sends playback straight there, with no browser tab
involved at all. Progress, play state, and the current track stay in sync in
Kopuz, and your OS media widget follows along too. Pick **kopuz (this app)** to
come back to the in-app player.

### Settings worth knowing

Both of these live on the Spotify row under **Settings → Media servers**:

- **Spotify playback browser.** Which browser gets the player tab. **Automatic**
  picks the first supported one it finds installed.
- **Spotify playback device.** What Kopuz should do when Spotify is already
  playing somewhere else as Kopuz starts up. **Other device** (the default)
  means Kopuz adopts that session and just syncs to it instead of yanking
  playback away from it. **This app** means Kopuz always plays locally.

### What you get

Saved tracks show up as favorites, saved albums as your library, and your
playlists are browsable. There is a **Discover** page with On repeat, Jump back
in, and All-time favorites, search across tracks/albums/artists, liking and
unliking, and scrobbling to Libre.fm and ListenBrainz like any other source.

### What Spotify limits

Most of the rough edges here come from Spotify's Development Mode, not from
Kopuz:

- **Search returns at most ten results per type.** Development Mode apps get a
  hard cap on the search endpoint.
- **Playlists are read-only.** You can browse and play them, but creating and
  editing playlists is not available for Spotify sources.
- **Playlists you only follow may look empty.** Spotify only exposes the tracks
  of playlists you own or collaborate on. Editorial playlists (Discover Weekly,
  Release Radar, and friends) are off limits to third-party apps entirely.
- **No downloads, no tag editing, no radio** for Spotify tracks.
- **No equalizer, crossfade, or gapless** on Spotify audio. The browser owns
  that audio pipeline, so Kopuz's own audio features do not apply to it.

### Troubleshooting

- **"Spotify playback needs Chrome, Edge, Brave, Chromium, Vivaldi, Helium, or
  Safari"** means none of those were found. Install one, then pick it under
  **Settings → Media servers**.
- **Sign-in never completes.** Check the redirect URI on your Spotify app
  character by character, and make sure nothing else is using port 8898.
- **Sign-in is refused for a friend's account.** Add them under **User
  Management** on your app first. Development Mode allows five users total.
- **Auth errors after the app has been closed for a while.** Kopuz refreshes the
  token on startup, so give it a moment. If it sticks, remove the Spotify source
  and add it again.
- **The Discover page is empty.** If you signed in before updating Kopuz, your
  token may predate the scopes Discover needs. Sign out and back in.
- **A track plays in the tab but Kopuz looks frozen**, or the other way around.
  Closing the player tab by hand disconnects the device. Press play again in
  Kopuz and it will open a fresh one.

## Logs & Debugging

Kopuz logs through [`tracing`](https://docs.rs/tracing). Most of this is
reachable from the app itself - **Settings → Logs** has **Open logs folder**,
**Export logs**, and an **Enable Performance Tracing** toggle - so users never
need a terminal to send a useful report.

### Where the files live

All files sit in the logs directory (the **Open logs folder** button jumps
straight here):

- Linux: `~/.cache/kopuz/logs/`
- macOS: `~/Library/Caches/moe.kopuz.kopuz/logs/`
- Windows: `%LOCALAPPDATA%\kopuz\kopuz\cache\logs\`

| File                    | What it is                                                                                       |
| ----------------------- | ------------------------------------------------------------------------------------------------ |
| `latest.log`            | The current session. Span timing + events; the live log.                                         |
| `kopuz-<timestamp>.log` | Previous sessions, archived on startup (last 10 kept). A restart never erases the run before it. |
| `crash-<timestamp>.txt` | Written **only on a crash** (Rust panic): message, backtrace, recent log tail, app/OS version.   |
| `kopuz-trace.json`      | Performance trace - only when tracing is enabled (see below). Overwritten each run.              |

Timestamps are UTC `YYYY-MM-DD_HH-MM-SS`, so the files sort chronologically.

### Triage cheat-sheet

**App crashed →** a `crash-<timestamp>.txt` is generated automatically. Ask the
user for **Settings → Logs → Export logs** (bundles `latest.log` + the newest
crash report into one file), or **Open logs folder** and grab the newest
`crash-*.txt`.

**Performance issue (freeze / slow load / stutter) →** ask the user to:

1. **Settings → Logs → enable "Performance Tracing"**, then **restart** the app
   (the toggle warns about this - the trace recorder is set up once at startup).
2. Reproduce the slow action.
3. **Quit the app** (this flushes the trace cleanly).
4. **Settings → Logs → Open logs folder** and send `kopuz-trace.json` (or
   **Export logs**).

Open the trace at [speedscope.app](https://speedscope.app) or
[ui.perfetto.dev](https://ui.perfetto.dev). Critical paths (YouTube stream
resolve, browse/search/pagination, mix radio, library scan, downloads, playback
transitions, per-component renders) are instrumented as named spans, and
worker-thread work nests under the action that launched it, so the trace shows
exactly where time goes. Turn it back off afterward - it adds overhead and grows
the trace file during long sessions.

### Power-user env vars

Log **verbosity** is controlled by env vars for terminal runs:

```bash
# Verbose (debug-level) logs for a session
KOPUZ_DEBUG=1 kopuz

# Fine-grained, per-module (overrides KOPUZ_DEBUG); standard tracing directive syntax
KOPUZ_LOG="server::ytmusic=trace,kopuz=debug" kopuz

# Deep render-tree profiling: Dioxus's own per-component render/diff spans
# (enable the trace toggle in Settings first; this just controls what's recorded)
KOPUZ_LOG="info,dioxus_core=trace" kopuz
```

`RUST_LOG` works too; `KOPUZ_LOG` takes precedence.

The **performance trace** is enabled only via **Settings → Logs → Enable
Performance Tracing** (then restart) - there's no env var for it; the UI is the
single source of truth. Off by default → zero overhead.

> Debug builds add a **Trigger crash** button in Settings → Logs to exercise the
> crash-report path. It's compiled out of release builds.

## Optimization

Kopuz is built to feel snappy even with large libraries. Here's what we do under
the hood:

- **Skip what's already indexed** - the scanner keeps a `HashSet` of every path
  it's already seen, so rescans only process new files. If you have 10,000
  tracks, and then add 5 new ones, Kopuz will not re-read the other 9995. This
  makes a huge difference, especially on HDDs.

- **Parallel startup loading** - on launch, library, config, playlists, and
  favorites all load in parallel with `tokio::join!`. Before this change,
  everything loaded sequentially and you'd stare at a blank window for a bit.
  Now it's near-instant.

- **Album art caching** - cover images get extracted once and saved to disk
  (`~/.cache/kopuz/covers/` on Linux, `~/Library/Caches/` on macOS). We also
  cache the macOS now-playing artwork object in memory so it doesn't re-decode
  the image every time the progress bar updates.

- **Lazy loading images** - album covers in search results, track rows, and
  genre views all use `loading="lazy"` so we're not loading hundreds of images
  at once when you scroll through a big library.

- **Non-blocking I/O** - all the heavy stuff (metadata parsing, file scanning,
  saving library state) runs on `spawn_blocking` threads so the UI never
  freezes. The main thread stays responsive even during a full library scan.

- **Smarter sorting** - we use `sort_by_cached_key` instead of regular
  `sort_by_key` for library views, which avoids recalculating the sort key (like
  `.to_lowercase()`) on every comparison. Small thing perhaps, but it adds up
  with thousands of tracks.

- **HTTP caching for artwork** - the custom `artwork://` protocol serves images
  with `Cache-Control: public, max-age=31536000` so the Webview doesn't
  re-request covers it already has.

Overall, these changes brought the rescan time down _significantly_ and the app
feels much more responsive, especially with libraries over 5000 tracks. Memory
usage stays reasonable too since we're not holding decoded images in memory
longer than needed.

## Tech Stack

- **GPUI**: UI framework of the Kopuz app
- **Dioxus**: UI framework of Kopuz Legacy
- **Symphonia**: Audio decoding library
- **Cpal**: Audio I/O library
- **Lofty**: Metadata parsing
- **SQLite / sqlx**: Local storage with compile-time-checked queries
- **TailwindCSS**: Styling framework based on CSS

## License

Copyright (c) 2026 Temidaradev and the Kopuz contributors

Licensed under the EUPL. See [LICENSE](LICENSE) for the full text of the
European Union Public Licence v. 1.2. The source code is available at
<https://github.com/Kopuz-org/kopuz>.

## Crypto Donation

- **Solana**: "2fapJYRztnTRLpJbmyEUnsuZ36AzLK2JrMmmLEfDqKpN"
- **Bitcoin**: "bc1qz94yz9xvufa6hxlvjzaajgd2zyfu86arn68hu4"
- **Monero**:
  "86mz3HxTrKyYpuvx78m6pufbXdwAnoyoZBztz6HyYrnM1XP5YVrMy9jTVRY5vzgGtkizACLpFwHEdafKTMoj6y8mAVgvWMz"
- **Ethereum**: "0xa490D50470cdFf837B6663F7f6cBe50B157224e5"
- **USDT on Solana Chain**: "GYmnAcrA5MbF6cUxT2m5d5cwdfr14qSY9WFYRwXxaibW"

## Credits

- Logo design by: Lucas Amorim -
  [His Instagram Account](https://www.instagram.com/yattets/)

## Star History

[![Star History Chart](https://star-history.dera.page/svg?repos=Kopuz-org/kopuz&type=date&legend=top-left)](https://star-history.dera.page/#Kopuz-org/kopuz&type=date&legend=top-left)
