# Plugins

A plugin adds a source to Kopuz, or an [integration](#integrations): something
that is not a library, such as a device or a service that follows what plays.
It is a WebAssembly component built against
the WIT package in [`daemon/plugins/sdk/wit/`](../daemon/plugins/sdk/wit), plus a `kopuz-plugin.toml` manifest that
says what it is, which services it serves, what each of them supports and
which hosts it may reach. The daemon runs it in a sandbox: no files (except
the read-only folders a plugin [may ask for](#reading-folders)), no
sockets of its own, no environment. Its only ways out are the `http` and
[`tcp`](#beyond-http) imports, and every request, redirect and connection is
checked against the hosts its manifest lists.
The database stays on the daemon's side; a plugin answers for the remote
service and the daemon caches what it returns.

Every source is a plugin, of one of three kinds:

- **Official sandboxed plugins** live in [`daemon/plugins/`](../daemon/plugins) and are
  built into Kopuz: Subsonic (and custom Subsonic-compatible servers),
  Jellyfin, Clippsly and SoundCloud. They update with Kopuz and cannot be
  removed.
- **Official native plugins** are YouTube Music, Apple Music, Spotify,
  Nextcloud, SMB and local folders. They need what the sandbox does not give
  (V8 for YouTube's signatures and PoTokens, a Widevine CDM, a browser for
  Spotify's playback, raw sockets, the filesystem), so their code is compiled
  into Kopuz and runs in-process. They register in the same plugin registry
  with a manifest, and a sandboxed plugin installed with one's id replaces it.
- **Community plugins** live in their authors' repositories and are installed
  from the marketplace under **Settings → Plugins** with one click.
  They always run sandboxed. They may add services of their own, which then
  show up in the source picker, marked experimental. They may not claim a
  service Kopuz serves itself, since that would hand them its sources'
  credentials.

<!-- coderabbit-ai-generated:v1 -->

<!-- coderabbit-ai-generated-section:v1:696efcf48b8f9f5e89de70971a8840ee60f0eaf11aa201fbb969a31f24e719b0 -->

In the legacy desktop app, open the marketplace under **Settings → Library → Plugins**.

<!-- /coderabbit-ai-generated:v1 -->

## Writing one

Start a `cdylib` crate that depends on
[`kopuz-plugin-sdk`](../daemon/plugins/sdk), implement `Source`, and export it:

```rust
use kopuz_plugin_sdk::{AuthOutcome, Connection, Source, SourceError, StreamInfo, StreamQuality};
use kopuz_plugin_sdk::http::Client;

pub struct Radio {
    http: Client,
    url: String,
}

impl Source for Radio {
    fn open(connection: Connection) -> Self {
        Radio { http: Client::new(), url: connection.url }
    }

    fn validate(&self) -> AuthOutcome {
        match self.http.get(&self.url).send() {
            Ok(response) if response.is_success() => AuthOutcome::Valid,
            _ => AuthOutcome::Unreachable,
        }
    }

    fn resolve_stream(&self, item_id: &str, _: StreamQuality) -> Result<StreamInfo, SourceError> {
        Ok(StreamInfo::url(format!("{}/stream/{item_id}", self.url)))
    }
}

kopuz_plugin_sdk::export_source!(Radio);
```

Every other operation has a default. Implement what the service does and
declare it in the manifest; the daemon never asks for an operation whose
capability is off. Calls block: the HTTP client looks like reqwest without
the `.await`, and the daemon runs each call on its own async runtime, a few
instances per source so a long sync never holds up the next track.

A `Track` carries the sample rate and bitrate; a lossless track's bit depth
goes to `kopuz_plugin_sdk::report_bit_depth(item_id, bits)` while the call
builds its tracks, so plugins built before it existed keep loading.
A tempo the service's metadata states goes to
`kopuz_plugin_sdk::report_bpm(item_id, bpm)` the same way.

Build it for `wasm32-wasip2` (the repository's toolchain file installs the
target):

```sh
cargo build --release --target wasm32-wasip2
```

[`daemon/plugins/examples/internet-archive`](../daemon/plugins/examples/internet-archive)
is a complete community plugin that adds a service of its own.

## The manifest

```toml
id = "internet-archive"      # unique; also its directory name
name = "Internet Archive"
version = "0.1.0"
api = "0.2"                  # the plugin API it was built against
description = "Albums and live recordings from archive.org."

[permissions]
# Hosts it may reach. `$server` is the address the source was added with;
# `*.example.com` matches example.com and every subdomain.
network = ["archive.org"]

[[service]]
id = "internet-archive"      # a new service, or an official plugin's slug
name = "Internet Archive"    # how a new service is shown in the picker
summary = "Freely licensed albums and live recordings"
icon = "M12 2L2 7..."        # optional SVG path in a 24x24 box
accent = "#428bca"           # optional
sign-in = "none"             # or "password", which the plugin's `login` exchanges, or "browser"
# url = "https://..."        # a hosted service's one address; leave out to ask for one
capabilities = { sync = true, downloads = true }
```

Capabilities default to off. The keys mirror the daemon's: `sync`,
`downloads`, `uploads`, `storage-quota`, `play-queue`,
`playlists = "none" | "add-remove" | "reorder"`,
`radio = ["track", "playlist", "search", "album", "artist", "tracks"]`,
`ratings` (`set-rating`), `artist-info` (`fetch-artist-info`),
`radio-stations` (`fetch-radio-stations`), `sonic-path` (`sonic-path`),
`favorites-sync = "instant" | "paginated"`, and the rest listed in
`daemon/plugin-host/src/manifest.rs`. A misspelled key is an error, not a
silently disabled feature.

An integration whose call kopuz times tightly, such as a transition, can
start a slow request with `RequestBuilder::start` and take its answer with
`Pending::collect` in a later call; until then `collect` hands the request
back, and dropping the `Pending` stops it. A plugin has at most eight such
requests at a time, each held to its `network` list as any other, given at
most five minutes and an answer of at most 16 MiB; they stop when its
instance closes. A source plugin's calls may run on different instances, so
it collects within the same call. These imports are new in API `0.2`.

A `network` entry is a host name, not an address. A name is checked where it
resolves; an address listed there would reach whatever it names without that
check, so the manifest is refused. `$server` covers the configured server,
whatever its address.

API 0.2 adds `set-rating`, `start-mix` (seeded by `album`, `artist` or `tracks`
in `radio`), `sonic-path`, `fetch-artist-info` and `fetch-radio-stations`; each
is unsupported unless the plugin implements it. Tracks carry
`play-count`, `last-played` and `rating`, and a radio or mix page
says its `basis` (`sonic` or `metadata`). `upload-track` takes the album the
file should join, `upload-album` sends several files as one new album, and
`upload-targets` says which of the two a source offers. The manifest's `api` is `"0.2"`.

A source built against an older API keeps working without a rebuild, but only
does what its API had. One built against 0.1 has no ratings, mixes, sonic
paths, artist details, radio stations or album uploads, and its tracks carry no
play counts. One built against 0.2 before albums were added to uploads
(Kopuz 1.1 and 1.2.0) uploads single files only. Rebuild with the current SDK
to add the rest. A plugin built against a 0.2 nightly from before Kopuz 1.1
fails to load and needs a rebuild.

### Beyond HTTP

Three imports serve a service that does more than answer HTTP requests.

- **`tcp`** (`kopuz_plugin_sdk::tcp::Stream`) is a TCP connection for a
  protocol of the service's own. It is held to the `network` list exactly as
  a request is: the host must be listed, and a name may not lead to this
  machine or its network unless it is the configured server. The stream
  implements `Read` and `Write`, and closes when dropped or when its instance
  is.
- **`browser`** (`kopuz_plugin_sdk::browser::sign_in`) is for a service whose
  sign-in the person finishes in their own browser, such as OAuth with a
  loopback redirect. A service with `sign-in = "browser"` gets a Sign in
  button instead of a form; the plugin's `login` then runs with an empty
  username and password, opens its authorize URL (on one of its `network`
  hosts, over HTTPS) and waits for the browser to come back to
  `http://127.0.0.1:<port><path>`. The call answers with the path and query of
  that redirect. An integration may call it from `validate`, when the person
  saves its fields, or from `run_action`, when they choose one of its actions,
  and keep the session in its [store](#keeping-a-store). Anywhere else it is
  refused, so only something the person started can open a page.
- **`decryption`** (`kopuz_plugin_sdk::report_stream_key`) tells the host
  that the stream `resolve_stream` returns is AES-128-CTR encrypted, with its
  key, its counter block and how many leading bytes are not audio. The host
  fetches the URL in ranges and decrypts as it reads, so the track seeks like
  any other. Such a stream is never downloaded or cached.

### Reading folders

A plugin for music that already sits on the computer, such as a game's song
library, can ask to read the folders the person picks for each of its sources:

```toml
[permissions]
folders = "read"
```

Its listing says so with `"folders": "read"`, and the Plugins page warns that
the plugin reads files in the folders picked for its sources, so it should
only be installed if it is trusted.

Each of a source's folders is mounted read-only, and nothing else is. On Linux
and macOS a folder keeps its path; on Windows `C:\Music` is mounted at
`/C:/Music`. `Connection.folders` names them as the plugin sees them. Such a
source's add form asks for folders instead of an address, and the source works
offline.

A stream URL or a cover the plugin returns may then be a path to a file in
those folders. The daemon opens the file itself after resolving links, and
refuses a path that leads outside the folders.

## Integrations

A plugin that is not a source declares an `[integration]` instead of any
`[[service]]`, with the fields the person fills in. It shows up under
**Settings → Connectivity**, beside ListenBrainz and Discord, with a toggle
named after the plugin above its own fields. Nothing runs until that toggle is on
and every required field has an answer; the plugin is then asked to check the
answers, and they are kept only if it accepts them. From then on the host keeps
one instance of it running, so a connection it opens stays open, and reopens it
when the answers change or a new build is installed.

```toml
id = "webhook"
name = "Webhook"
version = "0.1.0"
api = "0.2"
description = "Tells an address of your choice what kopuz is doing."

[permissions]
network = ["$server"]

[integration]
server = "url"               # the url field whose host `$server` names
listens = ["playback"]       # what the host tells it as it happens; see below
# panel = true               # shows live controls; see below
# icon = "M12 2L2 7..."      # optional SVG path in a 24x24 box

[[integration.field]]
key = "url"
label = "Address"
kind = "url"                 # text, secret, url, toggle or choice
placeholder = "http://homeassistant.local:8123/api/webhook/kopuz"
# default = "..."            # what a new setup starts with; never for a secret
# default-phone = "..."      # what a new setup on a phone starts with instead
required = true

[[integration.field]]
key = "token"
label = "Token"
kind = "secret"              # kept with the daemon's credentials, never sent back out
help = "Sent as a bearer token, for an address that asks for one."

# [[integration.field]]
# key = "mode"
# label = "Follow"
# kind = "choice"
# options = [{ value = "beat", label = "The beat" }, { value = "level", label = "The loudness" }]
```

A label, help line or option is shown as written, in the plugin's own words.
Field keys starting with `$` are the host's own. Every answer, secret or not,
is kept with the daemon's credentials rather than in a settings file.

`$server` works as it does for a source: it names the host of the address the
person typed in the `server` field, and only that host may be on this machine
or its network. A plugin for a local service, such as a device hub listening on
`ws://127.0.0.1:12345`, asks for the address with that as its `default`.

Implement `kopuz_plugin_sdk::integration::Integration` and export it with
`export_integration!`:

```rust
use kopuz_plugin_sdk::SourceError;
use kopuz_plugin_sdk::integration::{Integration, Settings};

pub struct Webhook {
    url: String,
}

impl Integration for Webhook {
    fn open(settings: Settings) -> Self {
        Webhook { url: settings.get("url").unwrap_or_default().to_string() }
    }

    fn validate(&self) -> Result<(), SourceError> {
        // Reach the address; an error is shown and the answers are not kept.
        Ok(())
    }
}

kopuz_plugin_sdk::export_integration!(Webhook);
```

An integration hears only what its `listens` list names:

- **`playback`** calls `on_playback` with a `PlaybackEvent`: `Started` with the
  track (its library key, title, artist, album, length and MusicBrainz ids) and
  where it began, then `Paused`, `Resumed` and `Seeked` with the position in
  milliseconds, and `Stopped`. An integration turned on partway through a track
  hears it start first. Events come one at a time, in order; one the plugin is
  too far behind on is dropped rather than held for it.
- **`audio`** calls `on_audio` about twenty times a second while music
  plays, with `AudioFrame`s: the mix's `level` and `peak`, the `low`
  (below about 200 Hz), `mid` and `high` (above about 2 kHz) bands, an
  `onset` that is high on a drum hit and near zero on a held note, and `beat`,
  set on an onset that stands out from the last second and comes at least a
  quarter second after the last beat. Levels are measured before the volume,
  so turning kopuz down does not quiet them. Nothing is measured while no
  plugin listens or nothing plays, and a plugin that falls behind misses frames
  rather than hearing them late. A device that pulses to the music needs
  nothing more than this.

- **`tick`** calls `on_tick` every `tick-ms` (a second unless the
  `[integration]` table says, and no less than 100), for a plugin that has to
  look for something itself, such as a button pressed on a remote. A tick
  still running when the next is due makes that one skip.

### Live controls

An integration with `controls = true` shows live controls, such as a status line,
a level meter, a button, a toggle, a slider or a choice. `panel` returns
sections of controls, asked a few times a second while someone looks, so answer
from what the plugin holds. `act` is called when the person changes one: with
`value` for a meter, toggle, slider or button, and `text` for a choice. The
last value of each toggle, slider and choice is kept with the plugin's answers
and passed to `act` again each time the integration opens, so a device's
setting survives a restart without the plugin storing it; an error from that
call is logged and the value kept. A control with `quick` set is also offered
from the player. Labels are shown as written.

### Actions

An integration can offer buttons in the app. Each is listed once in the
manifest, with where it is offered:

```toml
[[integration.action]]
id = "find"
label = "Play what the library finds for…"
places = ["palette"]                   # the command palette
ask = "Words to search the library for" # optional: asked first, handed over as `input`

[[integration.action]]
id = "more-by-artist"
label = "Play more by this artist"
places = ["track", "album", "artist"]  # a track's or a selection's menu, an album's, an artist's
```

Choosing one calls `run_action(id, target, input)`, where `target` is
`ActionTarget::None` from the palette, `Tracks(keys)` from a track menu or a
selection, `Album(id)` from an album's, or `Artist(key)` from an artist's.
`Ok(Some(text))` is shown as a
notice and `Err(text)` as a failure. Only a plugin that is turned on offers
its actions; the palette finds them by their label like its own commands, and
a menu lists them after kopuz's own. An action only runs where its manifest
offers it.

### Panels

An integration can also draw a small panel on an album's or an artist's page,
or as a tab beside the queue and the lyrics:

```toml
[[integration.panel]]
id = "more-by-artist"
title = "More by this artist"
places = ["album", "artist", "now-playing"]
```

On an album the panel sits under the tracks; on an artist it is a button
under the header that opens it. As a `now-playing` tab its title is the tab's
name, in the docked column and in the full player alike, and it is drawn again
for each track that starts. kopuz calls `render_panel(id, target)` with
`PanelTarget::Album(id)`, `PanelTarget::Artist(key)` or `PanelTarget::Track(key)`
for the track playing, and draws
the `Block`s it returns, in order: a `Heading`, a line of `Text`, `Tracks`
(library keys, shown as rows that play from the one clicked) and an `Action`
button that runs one of the plugin's own actions on the same target. The
plugin says what goes in the panel, never how it looks, so it matches the
rest of the app. A panel that returns no blocks or an `Err` is left out. It is drawn again when the page opens and when the
library changes.

### Lyrics

An integration can fill in lyrics kopuz's own sources have none for:

```toml
[integration]
provides = ["lyrics"]
```

When the local files, the server and the built-in lyric services all come up
empty, kopuz calls `lyrics(track)` on each plugin that provides them, in turn,
with the track's key, title, artist, album and length. The first
`Ok(Some(FoundLyrics::Lrc(text)))` or `Ok(Some(FoundLyrics::Plain(text)))`
is shown in the lyrics tab: LRC with `[mm:ss.xx]` line tags syncs line by
line, and `<mm:ss.xx>` word tags sync word by word. `Ok(None)` passes to the
next plugin. One that fails or takes longer than eight seconds is passed over.
Lyrics a plugin finds are kept for as long as kopuz runs, never stored, so
turning the plugin off takes them with it.

[`daemon/plugins/examples/lyrics-server`](../daemon/plugins/examples/lyrics-server)
asks an address of your choice, with the artist, title, album and length in
the query, and hands back whatever it answers.

### Radio

An integration can choose what plays when the queue runs out:

```toml
[integration]
provides = ["radio"]
```

With autoplay on, when the last track in the queue finishes, kopuz calls
`radio(seed, recent)` with the track that just ended and up to 50 keys of the
queue so far, newest last. The plugin answers with library track keys, which
are queued and played; keys the library does not have are dropped, and so are
the seed and anything in `recent`. When those run out it is asked again,
seeded with the last of them, so the music goes on for as long as it has
picks. Plugins are asked before the source's own radio, since the person
turned them on; an empty answer, a failure or a wait over ten seconds lets the
next plugin, then the source's radio, go on instead. This also gives a local
library, which has no radio of its own, something to play next. A plugin that
picks from the library needs `library = "read"` to know its keys.

The remote example below provides radio: more by the same artist, then the
rest of the library.

### Transitions

An integration can plan how one track goes into the next. The hook is in
place, but playback asks it only once the transition engine that plays these
plans lands; until then kopuz's own crossfade plays as before.

```toml
[integration]
provides = ["transitions"]
```

Once the track after the playing one is known, kopuz calls
`transition(outgoing, incoming)` with both tracks, and again for a plugin
that reads audio (`audio = "read"`) once both tracks are on disk: kopuz
fetches the next one ahead for it, and keeps a song that streams as its copy
once it has played whole. The answer is a `TransitionAnswer`: a `plan`, or
none, and `again_ms`, after which kopuz asks once more. A later plan replaces
the earlier one until the transition is under way. One call may take at most
seven seconds, so a plugin that waits on a server answers what it has and
asks to be asked again. A `TransitionPlan` is in seconds:

- `start`, where in the outgoing track the transition begins, `length`, and
  `entry`, where in the incoming track it starts playing;
- `step`, how far apart the curves' samples are, above 0;
- `bands`, where the high, mid (with its Q) and bass bands sit, in Hz;
- for each deck, `outgoing` and `incoming`, curves sampled every `step`:
  `volume` (linear), `speed` (rate), `high_db`, `mid_db` and `bass_db`, and
  an optional `highpass_hz`, all of one length per deck. Past its last
  sample a curve holds that value, so `length / step + 1` samples cover the
  whole transition and fewer are fine.

A plain crossfade is volume ramps with every other curve flat. The host turns
away a plan that is not whole, with a number that is not finite, a negative
time, a step of 0, an empty deck, curves of one deck of different lengths or
more than 8192 samples a curve, and asks the next plugin. No plan, a failure or an answer later
than three seconds before the transition leaves kopuz's own crossfade, so the
audio thread never waits on a plugin. The remote example plans an
equal-power fade that hands the bass from one track to the other halfway
when the album changes, and nothing within an album.

### Controlling playback

An integration that asks for it may play, pause, skip, seek, set the volume
and queue tracks:

```toml
[permissions]
playback = "control"
```

Its listing says so with `"playback": "control"`, and the Plugins page warns
before it is installed. It then calls `kopuz_plugin_sdk::integration::playback`:
`control(Command::Next)`, `control(Command::Seek(30_000))`,
`control(Command::Volume(0.5))`, or `queue(&keys, QueueMode::Replace)` with
library track keys, the ones playback events carry. Without the permission
every call is refused, and a source may not ask for it.

### Reading the library

An integration that asks for it may read the library:

```toml
[permissions]
library = "read"
```

Its listing says so with `"library": "read"`, and the Plugins page warns
before it is installed. `kopuz_plugin_sdk::integration::library` then has
`search(query, limit)`, `tracks(&keys)`, `album_tracks(id)`, `artist_tracks(key)`,
`tracks_page(offset, limit)` to walk every track, `playlists()` with each
one's track keys, `favorites()`, and `tempos(&keys)`, the tempo each track's
metadata states, `None` where it has none. A call hands back at most 500 tracks.
Without the permission every call is refused, and a source may not ask for it.

### Reading audio

An integration that asks for it may read decoded audio of library tracks:

```toml
[permissions]
audio = "read"
```

Its listing says so with `"audio": "read"`. `kopuz_plugin_sdk::integration::audio`
then has `excerpt(key, End::Head, seconds)` and `excerpt(key, End::Tail, seconds)`:
up to 120 seconds from the start or the end of the track, as one channel of
samples from -1 to 1 at about 11 kHz, with the `offset` of the first sample and
the track's `duration` in seconds. Only a track kopuz holds a file of is
decoded (a local file, a download or a cached copy); any other is refused with
"no copy of this track on disk", and nothing is fetched for the call. Without
the permission every call is refused, and a source may not ask for it.

A plugin whose audio work a setting turns off names that setting:

```toml
[integration]
audio-if = { field = "source", values = ["auto", "local"] }
```

While the field holds another value, kopuz fetches no tracks ahead for it and
asks it without waiting for files. With `default-phone = "audiomuse"` on that
field, a phone starts with the audio work off, to spare its battery.

### Keeping a store

An integration that asks for it may keep a small store of its own, which
survives restarts and which no other plugin sees:

```toml
[permissions]
storage = "own"
```

Its listing says so with `"storage": "own"`. `kopuz_plugin_sdk::integration::storage`
then has `get(key)`, `put(key, &bytes)`, `remove(key)` and `trim(keep)`. The
plugin encodes its values itself. A value is at most 64 KiB, and past 16 MiB the
store drops its least recently used entries; `get` and `put` count as a use,
and `trim(keep)` drops the least recently used until `keep` are left. Without
the permission every call is refused, and a source may not ask for it.

[`daemon/plugins/examples/remote`](../daemon/plugins/examples/remote) asks an
address for commands on each tick and carries them out, so a phone shortcut or
a script can work kopuz; `find <words>` plays what a library search finds. It
also offers a "More by this artist" panel and action on album and artist pages.

[`daemon/plugins/examples/webhook`](../daemon/plugins/examples/webhook) is a
complete one: it posts each playback event to an address as JSON, and each
beat too when its **Post beats** toggle is on. Its panel shows how the last
post went, a **Send test** button and a **Hold posts** toggle. An integration plugin is listed in the marketplace like any
other, with an empty `services` list and `"integration": true`; the Plugins
page marks it as one and, once it is installed, offers a Set up button that
opens Connectivity.

## Installing by hand

Put the manifest and the component in a directory of their own under the
plugin directory, which sits next to the library database
(`KOPUZ_PLUGIN_DIR` overrides it):

```text
plugins/
  internet-archive/
    kopuz-plugin.toml
    plugin.wasm
```

A plugin installed this way with an official plugin's id replaces the
official one, which is how a fix to an official plugin is tried without
rebuilding Kopuz.

The daemon compiles an installed plugin before it replaces anything, so one
that does not compile leaves the official plugin serving. It also watches the
plugin directory and swaps changed files in while it runs, once they have
stopped changing for two seconds. A call already running finishes on the old
version and every later call runs the new one; sources keep their rows and
credentials. New files that fail to compile, or whose manifest names a
different id than the directory had loaded, are ignored and the old version
keeps serving. New files that reach hosts the loaded version does not wait
until the user allows them: the Plugins page lists the update with the new
hosts, and Update loads it. The daemon records the hosts allowed for each
plugin in `.approved-hosts.toml` in the plugin directory, so such an update
still waits after a restart. Until it is allowed the new version stays
unloaded: an official plugin it would replace keeps serving, and a community
plugin is not loaded at all. A plugin the record does not name yet is taken as
allowed.

Inside the Flatpak, a plugin can also ship as an extension of the
`moe.kopuz.kopuz.Plugin` extension point: an extension
`moe.kopuz.kopuz.Plugin.<name>` on branch `25.08`, built with
`build-extension: true` and the prefix `/app/plugins/<name>`, that installs
`kopuz-plugin.toml` and `plugin.wasm` at that prefix's top level. The daemon
reads these at start, beneath the plugin directory: one replaces an official
plugin with its id, a plugin installed in the plugin directory replaces it, and
its hosts wait for the user the same way. Its files are read-only, so the
Plugins page tags it System and cannot remove one; `flatpak uninstall` does.

Outside the Flatpak, a system package or a Nix profile installs a plugin the
same way under `kopuz/plugins` in a data directory on `XDG_DATA_DIRS`
(`/usr/local/share` and `/usr/share` when it is unset), such as
`/usr/share/kopuz/plugins/<name>/`; `KOPUZ_PLUGIN_PATH` lists other
directories in their place. These load and behave as an extension's do, and
the package manager removes them.

## Publishing to the marketplace

The marketplace is a JSON index, by default
`https://raw.githubusercontent.com/Kopuz-org/plugins/main/index.json`
(`KOPUZ_PLUGIN_INDEX` overrides it, and a `file://` index works for testing).
A listing names where the manifest and the component are, and the SHA-256 of
each:

```json
{
  "schema": 1,
  "plugins": [
    {
      "id": "internet-archive",
      "name": "Internet Archive",
      "version": "0.1.0",
      "api": "0.2",
      "description": "Albums and live recordings from archive.org.",
      "author": "someone",
      "homepage": "https://github.com/someone/kopuz-internet-archive",
      "services": ["internet-archive"],
      "network": ["archive.org"],
      "folders": "none",
      "manifest": { "url": "https://.../kopuz-plugin.toml", "sha256": "..." },
      "component": { "url": "https://.../plugin.wasm", "sha256": "..." }
    }
  ]
}
```

Installing fetches both files over HTTPS, refuses either if its hash differs,
and refuses a manifest whose id, version, services, hosts, folder access or
`integration` flag differ from the listing; `folders` defaults to `"none"` and
`integration` to `false`. The index is fetched
again for the install, so the hosts the Plugins
page showed are sent with the request, and an install whose listing now reaches
other hosts is refused. The component is compiled once before anything is
written. The files are staged in a hidden directory, the installed version's
directory is moved aside, and the staged one is renamed into its place; the new
version then replaces the running one the same way a file dropped in by hand
does.

An installed plugin shows Update when the index lists another version, or the
same version with a component whose hash differs from the one installed.

Only sandboxed plugins swap this way. YouTube Music, Apple Music, Spotify,
Nextcloud, SMB and folders are native code inside the daemon, so a fix to
any of them ships with a new Kopuz build.

To try the flow locally, build the examples into a local marketplace and run
the app against it (`just plugin-market` alone writes the index and prints
the `KOPUZ_PLUGIN_INDEX` to use with a daemon started some other way):

```sh
just serve-market
```

## Validation

```sh
cargo fmt --all -- --check
SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
SQLX_OFFLINE=true cargo clippy --workspace --all-targets --release -- -D warnings
SQLX_OFFLINE=true cargo test -p kopuz-plugin-host
SQLX_OFFLINE=true cargo test -p kopuz-server --test plugin_sources
SQLX_OFFLINE=true cargo test -p kopuz-daemon --test plugin_market
cargo test -p kopuz-plugin-clippsly -p kopuz-plugin-soundcloud
```

A sandboxed packager that cannot run the nested cargo build of the official
plugins can build them first and set `KOPUZ_PLUGIN_WASM_DIR` to the directory
holding their `.wasm` files.
