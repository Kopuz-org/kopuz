<!--markdownlint-disable MD013 MD033 MD041 -->
<div align="center">
  <img src="data/banner.png" alt="Kopuz Logo" height="300"/>
  <h1>Kopuz</h1>
  <p>
    Kopuz is a modern, lightweight music player built with Rust and GPUI, with
    native WinUI 3, Android (Jetpack Compose), and experimental SwiftUI and Qt
    frontends backed by the shared <code>kopuzd</code> daemon.
  </p>
  <p><a href="https://kopuz.moe">kopuz.moe</a></p>
  <a href="https://discord.gg/K6Bmzw2E4M"><img src="https://img.shields.io/badge/Discord-5865F2?style=flat&logo=discord&logoColor=white" alt="Discord"></a>
  <img src="https://img.shields.io/badge/Rust-000000?style=flat&logo=rust&logoColor=white" alt="Rust">
  <img src="https://github.com/Kopuz-org/kopuz/actions/workflows/build.yml/badge.svg" alt="Build">
  <img src="https://github.com/user-attachments/assets/4af320bb-4653-4bc0-b3ed-1afcf29db8ec" alt="Kopuz">

<br/>
  <br/>
  <p>
    &emsp;<a href="https://flathub.org/apps/moe.kopuz.kopuz"><img src="https://dl.flathub.org/assets/badges/flathub-badge-en.svg" alt="Download on Flathub" height="60" align="middle"></a>&emsp;<a href="https://play.google.com/store/apps/details?id=moe.kopuz.kopuz"><img src="https://play.google.com/intl/en_us/badges/static/images/badges/en_badge_web_generic.png" alt="Get it on Google Play" height="88" align="middle"></a>&#8203;<a href="https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/Kopuz-org/kopuz"><img src="https://raw.githubusercontent.com/ImranR98/Obtainium/main/assets/graphics/badge_obtainium.png" alt="Get it on Obtainium" height="88" align="middle"></a>
  </p>
  <p>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/Kopuz-WinUI_1.5.0_x64-setup.exe"><img src="https://img.shields.io/badge/Windows-WinUI%20x64-0078D4?style=for-the-badge&logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0id2hpdGUiPjxwYXRoIGQ9Ik0wIDBoMTF2MTFIMHptMTMgMGgxMXYxMUgxM3pNMCAxM2gxMXYxMUgwem0xMyAwaDExdjExSDEzeiIvPjwvc3ZnPg==" alt="Download Kopuz WinUI for Windows x64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/Kopuz-WinUI_1.5.0_arm64-setup.exe"><img src="https://img.shields.io/badge/Windows-WinUI%20ARM64-0078D4?style=for-the-badge&logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0id2hpdGUiPjxwYXRoIGQ9Ik0wIDBoMTF2MTFIMHptMTMgMGgxMXYxMUgxM3pNMCAxM2gxMXYxMUgwem0xMyAwaDExdjExSDEzeiIvPjwvc3ZnPg==" alt="Download Kopuz WinUI for Windows ARM64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/Kopuz_1.5.0_x64-setup.exe"><img src="https://img.shields.io/badge/Windows-GPUI%20EXE-0078D4?style=for-the-badge&logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0id2hpdGUiPjxwYXRoIGQ9Ik0wIDBoMTF2MTFIMHptMTMgMGgxMXYxMUgxM3pNMCAxM2gxMXYxMUgwem0xMyAwaDExdjExSDEzeiIvPjwvc3ZnPg==" alt="Download Kopuz GPUI EXE for Windows x64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/Kopuz_1.5.0_x64.msi"><img src="https://img.shields.io/badge/Windows-GPUI%20MSI-0078D4?style=for-the-badge&logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0id2hpdGUiPjxwYXRoIGQ9Ik0wIDBoMTF2MTFIMHptMTMgMGgxMXYxMUgxM3pNMCAxM2gxMXYxMUgwem0xMyAwaDExdjExSDEzeiIvPjwvc3ZnPg==" alt="Download Kopuz GPUI MSI for Windows x64"></a>
  </p>
  <p>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/Kopuz_1.5.0_aarch64.dmg"><img src="https://img.shields.io/badge/macOS-GPUI%20DMG-000000?style=for-the-badge&logo=apple&logoColor=white" alt="Download Kopuz GPUI for macOS Apple Silicon"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/Kopuz-SwiftUI_1.5.0_aarch64.dmg"><img src="https://img.shields.io/badge/macOS-SwiftUI%20DMG-F05138?style=for-the-badge&logo=swift&logoColor=white" alt="Download Kopuz SwiftUI for macOS Apple Silicon"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases?q=nightly&expanded=true"><img src="https://img.shields.io/badge/macOS-Qt%20DMG%20(Experimental)-41CD52?style=for-the-badge&logo=qt&logoColor=white" alt="Download Kopuz Qt (Experimental) for macOS Apple Silicon"></a>
  </p>
  <p>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/Kopuz_1.5.0_x86_64.AppImage"><img src="https://img.shields.io/badge/Linux-AppImage-3584E4?style=for-the-badge&logo=linux&logoColor=white" alt="Download Kopuz AppImage for Linux x86_64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases?q=nightly&expanded=true"><img src="https://img.shields.io/badge/Linux-Qt%20AppImage%20(Experimental)-41CD52?style=for-the-badge&logo=qt&logoColor=white" alt="Download Kopuz Qt AppImage (Experimental) for Linux x86_64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/kopuz_1.5.0-1_amd64.deb"><img src="https://img.shields.io/badge/Linux-DEB%20x64-A81D33?style=for-the-badge&logo=debian&logoColor=white" alt="Download Kopuz DEB for Linux x86_64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/kopuz_1.5.0-1_arm64.deb"><img src="https://img.shields.io/badge/Linux-DEB%20ARM64-A81D33?style=for-the-badge&logo=debian&logoColor=white" alt="Download Kopuz DEB for Linux ARM64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/kopuz-1.5.0-1.x86_64.rpm"><img src="https://img.shields.io/badge/Linux-RPM%20x64-51A2DA?style=for-the-badge&logo=fedora&logoColor=white" alt="Download Kopuz RPM for Linux x86_64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/kopuz-1.5.0-1.aarch64.rpm"><img src="https://img.shields.io/badge/Linux-RPM%20ARM64-51A2DA?style=for-the-badge&logo=fedora&logoColor=white" alt="Download Kopuz RPM for Linux ARM64"></a>
    <a href="https://github.com/Kopuz-org/kopuz/releases/download/v1.5.0/kopuz-1.5.0-arm64-v8a.apk"><img src="https://img.shields.io/badge/Android-APK%20ARM64-3DDC84?style=for-the-badge&logo=android&logoColor=white" alt="Download Kopuz APK for Android ARM64"></a>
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
- **Bandcamp** lets you stream purchases through its Subsonic beta. Generate
  Subsonic credentials in Bandcamp's Fan Settings, then add a Subsonic source in
  Kopuz with `https://bandcamp.com/api/subsonic` and those credentials.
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
  search, and scrobbling, with playback through **Spotify Soloist**, a browser,
  or a **Spotify Connect** device. See [Spotify Setup](#spotify-setup).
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

[Desktop releases](https://github.com/Kopuz-org/kopuz/releases) include the GPUI
app, its daemon `kopuzd` and the command-line client `kopuzctl`, along with the
native WinUI 3 (Windows), experimental SwiftUI (macOS), and experimental Qt 6 /
QML (Linux x86_64 AppImage and macOS Apple Silicon DMG in
[Nightly releases](https://github.com/Kopuz-org/kopuz/releases?q=nightly&expanded=true),
or `nix run github:Kopuz-org/kopuz#kopuz-qt` on Linux — see
[apps/qt/README.md](apps/qt/README.md)) frontends. Android uses Jetpack Compose.

Every way to install Kopuz is in the
[wiki](https://github.com/Kopuz-org/kopuz/wiki):

- [Installation](https://github.com/Kopuz-org/kopuz/wiki/Installation): Flatpak,
  AUR, Homebrew, AppImage, Cargo and macOS
- [Nix](https://github.com/Kopuz-org/kopuz/wiki/Nix): `nix run`, the NixOS
  flake, the binary cache and hjem
- [Android](https://github.com/Kopuz-org/kopuz/wiki/Android): Google Play, the
  APK and building it yourself
- [Audio CDs](https://github.com/Kopuz-org/kopuz/wiki/Audio-CDs): playing and
  ripping discs
- [Building from Source](https://github.com/Kopuz-org/kopuz/wiki/Building-from-Source):
  dependencies, the three repositories and releases
- [Where Kopuz Keeps Its Files](https://github.com/Kopuz-org/kopuz/wiki/Where-Kopuz-Keeps-Its-Files)

## Kopuz Account

**The central Kopuz server does not support Jam or music sharing.** It does not
host, stream or transfer music files. Do not use it to share copyrighted
material. Jam requires a self-hosted Kopuzer server.

In Settings → Connectivity, register at `https://public-sync.kopuz.moe` using
your email and password. Create an encryption key on your first device. Sign in
and enter its recovery code on each additional device to sync favorites and play
counts. Keep the code somewhere safe.

The native Kopuz app also restores your sources, themes, layout, playback and
lyrics settings, and compatible Marketplace plugins on other devices using the
same frontend. Sign in to each music provider separately. Browser sessions,
local folders, audio devices and window positions stay on the device.

Remote control is off by default on the central server. Turn it on separately on
each device to control playback on your own account. Kopuz exchanges encrypted
commands and playback details, including track metadata and cover URLs. Each
device needs its own access to the music. Social sign-in and passkeys are only
available on self-hosted servers that support them.

## YouTube Music Setup

Signing in, the anonymous mode and Premium tracks are on the
[YouTube Music](https://github.com/Kopuz-org/kopuz/wiki/YouTube-Music) wiki
page.

## SoundCloud Setup

The one-time browser sign-in is on the
[SoundCloud](https://github.com/Kopuz-org/kopuz/wiki/SoundCloud) wiki page.

## Spotify Setup

Spotify playback requires Premium. You can set up Soloist to play music on your
desktop without keeping a browser tab open.

1. Create a [Spotify developer app](https://developer.spotify.com/dashboard)
   with `http://127.0.0.1:8898/callback` as its redirect URI. Add Spotify as a
   source and enter the Client ID. If you already signed in, open the source
   settings.
2. Enter your
   [personal Soloist API key](https://developer.spotify.com/dashboard/soloist).
   Kopuz saves it locally. On first play Kopuz looks for `soloist` on PATH. If
   needed, it downloads Spotify's latest build for Apple Silicon, Linux (x86-64,
   ARM32 or ARM64) or Windows x86-64, and again once that build expires. Update
   a `soloist` of your own yourself.
3. Play a track. When prompted, open Spotify on the same network and choose
   **Kopuz** from the device list. The latest track you picked starts
   automatically. Soloist remembers the pairing for this source.

Choose **Browser only** in Spotify source settings to use the browser player. In
automatic mode, if neither a saved key nor `SOLOIST_API_KEY` is available, Kopuz
checks for a running Soloist at `127.0.0.1:9090` before opening a browser. Keep
the WebSocket on loopback. For playback on another device or from Android,
choose a Spotify Connect device. Soloist outputs audio directly, so Kopuz's
equalizer and effects do not apply.

## Logs & Debugging

Where the logs live and what to send with a bug report are on the
[Logs and Debugging](https://github.com/Kopuz-org/kopuz/wiki/Logs-and-Debugging)
wiki page.

## Optimization

How Kopuz stays quick with large libraries is on the
[Performance](https://github.com/Kopuz-org/kopuz/wiki/Performance) wiki page.

## Tech Stack

- **GPUI**: UI framework of the primary desktop Kopuz app
- **Qt 6 / QML (cxx-qt)**: Experimental Qt desktop frontend (Linux & macOS)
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
