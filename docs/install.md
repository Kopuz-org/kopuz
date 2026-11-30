# Installing Kopuz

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

## Cargo (crates.io)

The crates.io package is the old 0.16.0 and releases do not update it, so prefer
any other method here. To install it anyway:

```bash
cargo install --locked kopuz
```

## NixOS / Nix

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

### Declarative configuration (hjem)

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

## Audio CDs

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

## Homebrew (macOS)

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

## AUR (Arch Linux)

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

## Flatpak (Recommended)

Kopuz is on Flathub. You can also install it from our own Flatpak repository, or
build it yourself from source.

### Option 1: Install from Flathub (recommended)

```bash
flatpak install flathub moe.kopuz.kopuz
```

### Option 2: Install pre-built from our repository

```bash
flatpak install --user --or-update \
    https://kopuz-org.github.io/kopuz-flatpak/moe.kopuz.kopuz.flatpakref
```

### Option 3: Build from source manifest

#### Requirements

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

## AppImage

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

## Android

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

## macOS

**Quarantine note:** If you downloaded a `.dmg` instead, macOS may block it. Run
once to clear the quarantine flag:

```bash
xattr -d com.apple.quarantine /Applications/Kopuz.app
```

## Where does Kopuz keep its files?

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
