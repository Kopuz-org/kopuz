<!--markdownlint-disable MD013 MD033 MD041 -->
<div align="center">
  <img src="data/banner.png" alt="Kopuz Logo" height="300"/>
  <h1>Kopuz</h1>
  <p>
    A fast, native music player for your local files, your own server and the
    streaming services you already use. Written in Rust.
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

Kopuz puts your music folder, your Jellyfin or Subsonic server, SMB shares,
audio CDs, YouTube Music, SoundCloud and Spotify into one library. Under the
hood it is two parts: `kopuzd`, a small daemon that owns the library and plays
the audio, and an app that talks to it. You can also drive it from a terminal
with [`kopuzctl`](docs/cli.md).

## Features

|              |                                                                                                                                     |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| **Sources**  | Local folders, Jellyfin, Subsonic and Navidrome, [SMB shares](docs/smb.md), audio CDs, YouTube Music, SoundCloud, Spotify, Clippsly |
| **Library**  | Artists, albums, genres, playlists, favorites synced to your server, play counts, instant search                                    |
| **Playback** | 10-band equalizer, crossfade, synced lyrics, mix radio, mono and channel swap                                                       |
| **Desktop**  | System media controls on Linux, macOS and Windows, tray, mini player, Discord status                                                |
| **Looks**    | Themes, your own theme and font, [matugen and pywal colors](docs/matugen-pywal.md), reduced motion                                  |
| **Extras**   | ListenBrainz scrobbling, YouTube downloads, [plugins](docs/plugins.md), 28 languages                                                |
| **Control**  | [`kopuzctl`](docs/cli.md), a [gRPC API](docs/api.md) and [`kopuz://` links](docs/protocol.md)                                       |

Every feature, with the details, is in the [feature list](docs/features.md).

## Install

| Where           | How                                                                                                                 |
| --------------- | ------------------------------------------------------------------------------------------------------------------- |
| Flatpak         | `flatpak install flathub moe.kopuz.kopuz`                                                                           |
| Arch (AUR)      | `paru -S kopuz` (or `kopuz-bin`)                                                                                    |
| macOS           | `brew install --cask --no-quarantine kopuz-org/tap/kopuz`                                                           |
| Nix             | `nix run github:Kopuz-org/kopuz`                                                                                    |
| Android         | [Google Play](https://play.google.com/store/apps/details?id=moe.kopuz.kopuz), or the APK from releases              |
| Everything else | AppImage, `.deb`, `.rpm` and Windows installers on the [releases page](https://github.com/Kopuz-org/kopuz/releases) |

To get the prebuilt Nix package instead of compiling it, add the cache:

```nix
nix.settings = {
  substituters = [ "https://kopuz.cachix.org" ];
  trusted-public-keys = [ "kopuz.cachix.org-1:J2X3AnAYhKTJW5S3aCLoA1ckonQXVNZMQvhZA0YAufw=" ];
};
```

Each release has two apps on the same `kopuzd`: **Kopuz**, the native one, and
**Kopuz Legacy**, the previous Dioxus interface. They share your library and
settings.

The [install guide](docs/install.md) covers the NixOS flake and hjem, audio CDs,
AppImage quirks, building the Android app and where Kopuz keeps its files.

## Sources

Local folders, Jellyfin and Subsonic are added from the sources page in
Settings. YouTube Music, SoundCloud and Spotify need a one-time setup, explained
in [setting up streaming sources](docs/sources.md).

## Building

```bash
git clone --recurse-submodules https://github.com/Kopuz-org/kopuz
cd kopuz
(cd apps/legacy && npm ci)
just serve
```

The apps live in their own repositories,
[kopuz-gpui](https://github.com/Kopuz-org/kopuz-gpui) and
[kopuz-legacy](https://github.com/Kopuz-org/kopuz-legacy), as submodules here.
[Developing Kopuz](docs/development.md) has the dependencies for each distro,
how the three repositories release together, and the checks to run. When
something goes wrong, see [logs and debugging](docs/troubleshooting.md).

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
