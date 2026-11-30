# Setting up streaming sources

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
