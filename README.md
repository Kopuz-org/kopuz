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
audio CDs, YouTube Music, SoundCloud and Spotify into one library, with one
queue, one search and one set of playlists. It runs on Linux, macOS, Windows and
Android.

## Features

| Area            | What you get                                                                                       |
| --------------- | -------------------------------------------------------------------------------------------------- |
| **Your files**  | Local folders, [SMB shares](docs/smb.md) and audio CDs, with tags, cover art and fast rescans      |
| **Your server** | Jellyfin and Subsonic or Navidrome, with favorites and playlists synced to the server              |
| **Streaming**   | YouTube Music (signed in or anonymous), SoundCloud, Spotify Premium, Clippsly                      |
| **Listening**   | Synced lyrics, a 10-band equalizer, crossfade, channel modes and mix radio from any track          |
| **Offline**     | Download tracks, rip CDs to FLAC, and save YouTube links as tagged files in your library           |
| **Desktop**     | Media keys and Now Playing on Linux, macOS and Windows, a tray icon, a mini player, Discord status |
| **Phone**       | The same app on Android, with Android Auto in the car                                              |
| **Looks**       | Themes, your own theme and font, [matugen and pywal colors](docs/matugen-pywal.md)                 |
| **Extras**      | ListenBrainz scrobbling, play counts, [plugins](docs/plugins.md), 28 languages                     |

Every feature, with the details, is in the [feature list](docs/features.md).

## How it works

Kopuz is two parts. `kopuzd` is a small daemon that owns your library, your
accounts and the audio. The app you see talks to it over a local socket, and
starts it when it is not running. Because the daemon does the work, you can also
drive it from a terminal with [`kopuzctl`](docs/cli.md), from your own code
through its [gRPC API](docs/api.md), or from a web page with a
[`kopuz://` link](docs/protocol.md).

Each release has two apps on the same daemon: **Kopuz**, the native one, and
**Kopuz Legacy**, the previous Dioxus interface. They share your library and
settings.

## Install

| Where          | How                                                                                                           |
| -------------- | ------------------------------------------------------------------------------------------------------------- |
| Flatpak        | `flatpak install flathub moe.kopuz.kopuz`                                                                     |
| Arch (AUR)     | `paru -S kopuz`, or `kopuz-bin` for the prebuilt one                                                          |
| Debian, Fedora | `.deb` and `.rpm` on the [releases page](https://github.com/Kopuz-org/kopuz/releases)                         |
| Other Linux    | The AppImage on the releases page                                                                             |
| macOS          | `brew install --cask --no-quarantine kopuz-org/tap/kopuz`                                                     |
| Windows        | The installer on the releases page                                                                            |
| Android        | [Google Play](https://play.google.com/store/apps/details?id=moe.kopuz.kopuz), or the APK on the releases page |
| Nix            | `nix run github:Kopuz-org/kopuz`                                                                              |

On NixOS, add the flake and the binary cache, so you download Kopuz instead of
building it:

```nix
# flake.nix
inputs.kopuz.url = "github:Kopuz-org/kopuz";

# configuration.nix
nix.settings = {
  substituters = [ "https://kopuz.cachix.org" ];
  trusted-public-keys = [ "kopuz.cachix.org-1:J2X3AnAYhKTJW5S3aCLoA1ckonQXVNZMQvhZA0YAufw=" ];
};
environment.systemPackages = [ inputs.kopuz.packages.${pkgs.stdenv.hostPlatform.system}.default ];
```

The [install guide](docs/install.md) has the rest: managing settings with hjem,
audio CD libraries, AppImage quirks, building the Android app, and where Kopuz
keeps its files.

## Sources

| Source                                 | How to add it                                                                                           |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Local folders, Jellyfin, Subsonic, SMB | The sources page in Settings                                                                            |
| Audio CDs                              | Insert the disc; Kopuz asks whether to play it ([needs libcdio](docs/install.md#audio-cds))             |
| YouTube Music                          | Sign in once through your browser, or use it anonymously ([setup](docs/sources.md#youtube-music-setup)) |
| SoundCloud                             | Sign in once through your browser ([setup](docs/sources.md#soundcloud-setup))                           |
| Spotify                                | Premium and a Spotify app of your own ([setup](docs/sources.md#spotify-setup))                          |

## Building

```bash
git clone --recurse-submodules https://github.com/Kopuz-org/kopuz
cd kopuz
(cd apps/legacy && npm ci)
just serve
```

`just serve` starts the legacy app on a debug daemon of its own, and
`just gpui run` does the same for the native app. The apps live in their own
repositories, [kopuz-gpui](https://github.com/Kopuz-org/kopuz-gpui) and
[kopuz-legacy](https://github.com/Kopuz-org/kopuz-legacy), as submodules here.

## Documentation

- [Install guide](docs/install.md): every platform, NixOS and hjem, audio CDs,
  Android builds
- [Streaming sources](docs/sources.md): YouTube Music, SoundCloud and Spotify
  setup
- [Feature list](docs/features.md): everything Kopuz does, in detail
- [Developing Kopuz](docs/development.md): dependencies, the three repositories,
  releases
- [Logs and debugging](docs/troubleshooting.md): where logs live and what to
  send with a bug
- [`kopuzctl`](docs/cli.md), [API](docs/api.md),
  [`kopuz://` links](docs/protocol.md), [plugins](docs/plugins.md),
  [SMB](docs/smb.md), [matugen and pywal](docs/matugen-pywal.md)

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
