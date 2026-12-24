mod watch;

use std::io::{self, Read, Write};
use std::path::PathBuf;

use api::{ApiError, FieldValue, KopuzApi, LoopMode, PlayerCommand};
use clap::{Args, CommandFactory as _, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};

pub use clap_complete::Shell;
pub use watch::{run_watch, stdout_closed};

pub fn write_completions(shell: Shell, mut out: impl Write) -> io::Result<()> {
    // `generate` panics when a write fails, as it does once the reader has closed the pipe.
    let mut script = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), "kopuzctl", &mut script);
    if shell == Shell::Fish {
        for command in Cli::command().get_subcommands() {
            let used = format!("__fish_kopuzctl_using_subcommand {}", command.get_name());
            write_fish_choices(command, &used, &mut script)?;
            for nested in command.get_subcommands() {
                let name = nested.get_name();
                let used = format!("{used}; and __fish_seen_subcommand_from {name}");
                write_fish_choices(nested, &used, &mut script)?;
            }
        }
    }
    out.write_all(&script)
}

/// The words an argument takes, such as `shuffle on`, which clap's fish script leaves out.
fn write_fish_choices(command: &clap::Command, used: &str, out: &mut Vec<u8>) -> io::Result<()> {
    for argument in command.get_positionals() {
        let choices: Vec<_> = argument
            .get_possible_values()
            .iter()
            .map(|choice| choice.get_name().to_string())
            .collect();
        if !choices.is_empty() {
            let choices = choices.join(" ");
            writeln!(
                out,
                "complete -c kopuzctl -n \"{used}; and not __fish_seen_subcommand_from {choices}\" -f -a \"{choices}\""
            )?;
        }
    }
    Ok(())
}

#[derive(Parser)]
#[command(
    name = "kopuzctl",
    version,
    about = "Control a running Kopuz app or daemon"
)]
pub struct Cli {
    /// Unix socket or Windows pipe to connect to.
    #[arg(long, global = true, env = "KOPUZ_SOCKET", conflicts_with = "address")]
    pub socket: Option<PathBuf>,
    /// TCP host:port served by kopuzd --listen.
    #[arg(long, global = true)]
    pub address: Option<String>,
    /// Print machine-readable JSON.
    #[arg(long, global = true)]
    pub json: bool,
    /// Maximum seconds to wait for the daemon, including browser sign-in.
    #[arg(long, global = true, default_value = "300", value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout: u64,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Show daemon and playback status.
    Status,
    /// Stream live playback and library events as NDJSON (for status bars).
    Watch {
        /// Also emit periodic playback position updates while playing.
        #[arg(long)]
        position: bool,
    },
    /// Generate shell completion scripts for kopuzctl.
    Completions {
        #[arg(value_enum)]
        shell: Shell,
    },
    /// Resume playback, play library track keys, or play the top search match.
    Play {
        keys: Vec<String>,
        /// Search the library/active source and play matching track(s).
        #[arg(long, conflicts_with = "keys")]
        search: Option<String>,
        /// Queue the tracks right after the current one instead of replacing the queue.
        #[arg(long, conflicts_with = "append")]
        next: bool,
        /// Queue the tracks at the end instead of replacing the queue.
        #[arg(long)]
        append: bool,
    },
    /// Queue track keys (or a --search match) right after the current track.
    PlayNext {
        keys: Vec<String>,
        /// Search the library/active source and queue the top match next.
        #[arg(long, conflicts_with = "keys")]
        search: Option<String>,
    },
    /// Pause playback.
    Pause,
    /// Toggle playback.
    Toggle,
    /// Stop playback; the daemon keeps running.
    Stop,
    /// Play the next track.
    Next,
    /// Play the previous track.
    Previous,
    /// Seek to an absolute position in seconds.
    Seek { seconds: u64 },
    /// Set volume from 0 to 100.
    Volume {
        #[arg(value_parser = clap::value_parser!(u8).range(0..=100))]
        percent: u8,
    },
    /// Set playback speed from 0.5 to 2.0; the pitch moves with it.
    Speed {
        #[arg(value_parser = parse_speed)]
        speed: f32,
    },
    /// Toggle or set shuffle mode.
    Shuffle {
        #[arg(value_enum)]
        mode: Option<ToggleMode>,
    },
    /// Cycle or set repeat/loop mode.
    Repeat {
        #[arg(value_enum)]
        mode: Option<RepeatMode>,
    },
    /// Favorite, unfavorite, or toggle favorite on the current track (or a given key).
    Like {
        /// Track key; defaults to the currently playing track.
        key: Option<String>,
        /// Remove from favorites instead of adding.
        #[arg(long, conflicts_with = "toggle")]
        unlike: bool,
        /// Toggle favorite state instead of setting it on.
        #[arg(long)]
        toggle: bool,
    },
    /// Show lyrics for the current track (or a given track key).
    Lyrics {
        /// Track key; defaults to the currently playing track.
        key: Option<String>,
        /// Format synced lines with LRC timestamps when available.
        #[arg(long)]
        synced: bool,
    },
    /// List a window of the playback queue.
    Queue(PageArgs),
    /// Manage and play playlists.
    Playlist {
        #[command(subcommand)]
        command: PlaylistCommand,
    },
    /// Search the active source's indexed library.
    Search {
        query: String,
        #[command(flatten)]
        page: PageArgs,
    },
    /// List services or describe a service's setup fields.
    Services { id: Option<String> },
    /// Configure and select music sources.
    Source {
        #[command(subcommand)]
        command: SourceCommand,
    },
    /// List or manage background library jobs.
    Jobs {
        #[command(subcommand)]
        command: Option<JobCommand>,
    },
}

#[derive(Args)]
pub struct PageArgs {
    #[arg(long, default_value = "0")]
    pub offset: u32,
    #[arg(long, default_value = "50", value_parser = clap::value_parser!(u32).range(1..=200))]
    pub limit: u32,
}

impl From<PageArgs> for api::Page {
    fn from(value: PageArgs) -> Self {
        Self {
            offset: value.offset,
            limit: value.limit,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum ToggleMode {
    On,
    Off,
    Toggle,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum RepeatMode {
    Off,
    Queue,
    Track,
    Cycle,
}

#[derive(Subcommand)]
pub enum PlaylistCommand {
    /// List all playlists and their track counts.
    List,
    /// Show the tracks inside a playlist.
    Show { id: String },
    /// Create a new playlist, optionally populated with track keys.
    Create { name: String, keys: Vec<String> },
    /// Rename an existing playlist.
    Rename { id: String, name: String },
    /// Delete a playlist.
    Delete { id: String },
    /// Append one or more track keys to a playlist.
    Add {
        id: String,
        #[arg(required = true)]
        keys: Vec<String>,
    },
    /// Remove a track from a playlist by 0-based index.
    Remove { id: String, index: u32 },
    /// Play or queue a playlist.
    Play {
        id: String,
        /// Queue right after the current track.
        #[arg(long, conflicts_with = "append")]
        next: bool,
        /// Append to the end of the queue.
        #[arg(long)]
        append: bool,
    },
}

#[derive(Subcommand)]
pub enum SourceCommand {
    /// List configured sources and their IDs.
    List,
    /// Create a source using fields published by the daemon.
    Add {
        service: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        url: Option<String>,
        #[arg(long = "field", value_parser = parse_field)]
        fields: Vec<FieldValue>,
        /// Read one write-only setup field from standard input.
        #[arg(long, value_name = "FIELD")]
        secret_stdin: Option<String>,
        #[arg(long)]
        activate: bool,
    },
    /// Sign in with a password, or open browser sign-in when username is omitted.
    Login {
        id: String,
        #[arg(long)]
        username: Option<String>,
        #[arg(long, requires = "username")]
        password_stdin: bool,
    },
    /// Store a token obtained elsewhere, without printing it.
    Token {
        id: String,
        #[arg(long)]
        user_id: Option<String>,
        #[arg(long)]
        secret_stdin: bool,
    },
    /// Make a source active.
    Use { id: String },
    /// Check a source's connection and authentication.
    Check { id: String },
    /// Remove stored credentials from a source.
    Logout { id: String },
    /// Delete a configured source.
    Remove { id: String },
}

#[derive(Subcommand)]
pub enum JobCommand {
    /// Start a library scan or synchronization.
    Start {
        #[arg(value_enum)]
        kind: Job,
    },
    /// Cancel a background job.
    Cancel { id: String },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Job {
    Scan,
    LibrarySync,
    FavoritesSync,
    PlaylistSync,
}

/// A folder-list answer as the daemon reads it: a JSON list of paths passes through, and anything else is one path.
fn directories_value(key: &str, raw: &str) -> Result<String, ApiError> {
    if !raw.trim_start().starts_with('[') {
        return Ok(api::encode_directories(&[raw.to_string()]));
    }
    serde_json::from_str::<Vec<String>>(raw)
        .map(|paths| api::encode_directories(&paths))
        .map_err(|_| {
            ApiError::invalid_input(format!(
                "--field {key} takes a path or a JSON list of paths, like {key}='[\"/music\",\"/more\"]'"
            ))
        })
}

fn parse_field(value: &str) -> Result<FieldValue, String> {
    let (key, value) = value.split_once('=').ok_or("use KEY=VALUE for --field")?;
    if key.trim().is_empty() {
        return Err("a field name cannot be empty".into());
    }
    Ok(FieldValue::new(key, value))
}

impl Command {
    pub fn secret_input(&self) -> Option<bool> {
        match self {
            Self::Source {
                command:
                    SourceCommand::Add {
                        secret_stdin: Some(_),
                        ..
                    },
            } => Some(true),
            Self::Source {
                command:
                    SourceCommand::Login {
                        username: Some(_),
                        password_stdin,
                        ..
                    },
            } => Some(*password_stdin),
            Self::Source {
                command: SourceCommand::Token { secret_stdin, .. },
            } => Some(*secret_stdin),
            _ => None,
        }
    }
}

pub fn read_secret(input: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    input.take(65_537).read_to_end(&mut bytes)?;
    if bytes.len() > 65_536 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "secret exceeds 64 KiB",
        ));
    }
    let mut secret = String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "secret must be UTF-8"))?;
    if secret.ends_with('\n') {
        secret.pop();
        if secret.ends_with('\r') {
            secret.pop();
        }
    }
    if secret.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "secret cannot be empty",
        ));
    }
    Ok(secret)
}

fn source_row(source: api::SourceInfo) -> Value {
    json!({
        "id": source.id,
        "name": source.name,
        "service": source.service.id,
        "active": source.active,
        "authenticated": source.authenticated,
        "state": source.state.map(|state| format!("{state:?}").to_lowercase()),
    })
}

fn track_row(track: api::TrackInfo) -> Value {
    json!({
        "key": track.key,
        "title": track.title,
        "artist": track.artist,
        "album": track.album,
        "duration_ms": track.duration_ms,
    })
}

fn secret(value: Option<String>) -> Result<String, ApiError> {
    value
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::invalid_input("a nonempty secret is required"))
}

pub async fn execute(
    api: &dyn KopuzApi,
    command: Command,
    input: Option<String>,
) -> Result<Value, ApiError> {
    let status = match api.handshake().await? {
        api::Handshake::Ready(status) => status,
        api::Handshake::Mismatched { daemon, client } => {
            return Err(ApiError::unsupported(format!(
                "protocol mismatch: daemon {daemon}, client {client}; install matching Kopuz versions"
            )));
        }
    };
    let player_command = match command {
        Command::Pause => Some(PlayerCommand::Pause),
        Command::Toggle => Some(PlayerCommand::Toggle),
        Command::Stop => Some(PlayerCommand::Stop),
        Command::Next => Some(PlayerCommand::Next),
        Command::Previous => Some(PlayerCommand::Previous),
        Command::Seek { seconds } => Some(PlayerCommand::Seek {
            position_ms: seconds
                .checked_mul(1000)
                .ok_or_else(|| ApiError::invalid_input("seek position is too large"))?,
            expected_token: None,
        }),
        Command::Volume { percent } => Some(PlayerCommand::SetVolume {
            volume: f32::from(percent) / 100.0,
        }),
        Command::Speed { speed } => Some(PlayerCommand::SetSpeed { speed }),
        Command::Play {
            ref keys,
            ref search,
            next: false,
            append: false,
        } if keys.is_empty() && search.is_none() => Some(PlayerCommand::Play),
        _ => None,
    };
    if let Some(command) = player_command {
        return Ok(json!({"revision": api.player_command(command).await?.rev}));
    }
    match command {
        Command::Status => {
            let state = api.player_state().await?;
            Ok(json!({
                "version": status.version,
                "uptime_seconds": status.uptime_secs,
                "protocol_revision": status.proto_revision,
                "phase": format!("{:?}", state.phase).to_lowercase(),
                "volume_percent": (state.volume * 100.0).round(),
                "muted": state.muted,
                "speed": state.rate(),
                "shuffle": state.queue.shuffle,
                "repeat": watch::loop_mode_label(state.queue.loop_mode),
                "queue_length": state.queue.length,
                "position_ms": watch::interpolated_position_ms(&state),
                "duration_ms": state.track.as_ref().and_then(|t| t.duration_ms),
                "bit_perfect": state.signal_path.as_ref().map(|sp| sp.bit_perfect),
                "track": state.track.map(|track| format!("{} — {}", track.artist, track.title)),
                "output": state.output.map(|output| json!({
                    "name": output.name,
                    "kind": format!("{:?}", output.kind).to_lowercase(),
                    "system_default": output.system_default,
                })),
            }))
        }
        Command::Play {
            keys,
            search,
            next,
            append,
        } => {
            let keys = resolve_play_keys(api, keys, search).await?;
            let (mode, start_index) = match (next, append) {
                (true, _) => (api::QueueMode::PlayNext, None),
                (false, true) => (api::QueueMode::Append, None),
                (false, false) => (api::QueueMode::Replace, Some(0)),
            };
            let ack = api
                .set_queue(api::SetQueueRequest {
                    mode,
                    context: api::QueueContext::Tracks { keys: keys.clone() },
                    start_index,
                    shuffle: None,
                })
                .await?;
            Ok(json!({"revision": ack.rev, "queued": keys.len()}))
        }
        Command::PlayNext { keys, search } => {
            let keys = resolve_play_keys(api, keys, search).await?;
            let ack = api
                .set_queue(api::SetQueueRequest {
                    mode: api::QueueMode::PlayNext,
                    context: api::QueueContext::Tracks { keys: keys.clone() },
                    start_index: None,
                    shuffle: None,
                })
                .await?;
            Ok(json!({"revision": ack.rev, "queued": keys.len()}))
        }
        Command::Shuffle { mode } => {
            let state = api.player_state().await?;
            let next_shuffle = match mode.unwrap_or(ToggleMode::Toggle) {
                ToggleMode::On => true,
                ToggleMode::Off => false,
                ToggleMode::Toggle => !state.queue.shuffle,
            };
            let ack = api
                .player_command(PlayerCommand::SetMode {
                    shuffle: Some(next_shuffle),
                    loop_mode: None,
                })
                .await?;
            Ok(json!({"revision": ack.rev, "shuffle": next_shuffle}))
        }
        Command::Repeat { mode } => {
            let state = api.player_state().await?;
            let next_mode = match mode.unwrap_or(RepeatMode::Cycle) {
                RepeatMode::Off => LoopMode::None,
                RepeatMode::Queue => LoopMode::Queue,
                RepeatMode::Track => LoopMode::Track,
                RepeatMode::Cycle => state.queue.loop_mode.next(),
            };
            let ack = api
                .player_command(PlayerCommand::SetMode {
                    shuffle: None,
                    loop_mode: Some(next_mode),
                })
                .await?;
            Ok(json!({
                "revision": ack.rev,
                "repeat": watch::loop_mode_label(next_mode),
            }))
        }
        Command::Like {
            key,
            unlike,
            toggle,
        } => {
            let key = resolve_target_track_key(api, key).await?;
            let desired = if toggle {
                let favs = api.favorites().await?;
                !favs.refs.iter().any(|r| r == &key)
            } else {
                !unlike
            };
            api.set_favorite(key.clone(), desired).await?;
            Ok(json!({"key": key, "favorite": desired}))
        }
        Command::Lyrics { key, synced } => {
            let key = resolve_target_track_key(api, key).await?;
            let lyrics = api.lyrics(key.clone()).await?;
            let text = format_lyrics(&lyrics, synced);
            Ok(json!({
                "key": key,
                "synced": !lyrics.synced.is_empty(),
                "lyrics": text,
            }))
        }
        Command::Playlist { command } => execute_playlist(api, command).await,
        Command::Queue(page) => {
            let queue = api.queue_window(page.into()).await?;
            Ok(Value::Array(
                queue
                    .items
                    .into_iter()
                    .map(|item| {
                        let mut row = track_row(item.track);
                        row["index"] = json!(item.index);
                        row
                    })
                    .collect(),
            ))
        }
        Command::Search { query, page } => {
            let tracks = api
                .tracks(
                    api::TrackFilter {
                        search: Some(query),
                        ..Default::default()
                    },
                    page.into(),
                )
                .await?;
            Ok(Value::Array(
                tracks.items.into_iter().map(track_row).collect(),
            ))
        }
        Command::Services { id } => {
            let services = api.services().await?;
            if let Some(id) = id {
                let service = services
                    .into_iter()
                    .find(|service| service.id == id)
                    .ok_or_else(|| ApiError::not_found("no such service"))?;
                Ok(Value::Array(
                    service
                        .fields
                        .into_iter()
                        .map(|field| {
                            let choices: Vec<_> = match &field.kind {
                                api::FieldKind::Choice { options, .. }
                                | api::FieldKind::Radio { options } => {
                                    options.iter().map(|option| option.value.clone()).collect()
                                }
                                _ => Vec::new(),
                            };
                            json!({
                                "key": field.key,
                                "required": field.required,
                                "secret": matches!(field.kind, api::FieldKind::Secret),
                                "default": field.value,
                                "choices": choices,
                            })
                        })
                        .collect(),
                ))
            } else {
                Ok(Value::Array(
                    services
                        .into_iter()
                        .map(|service| {
                            json!({
                                "id": service.id,
                                "experimental": service.experimental,
                            })
                        })
                        .collect(),
                ))
            }
        }
        Command::Source { command } => execute_source(api, command, input).await,
        Command::Jobs { command } => match command {
            None => Ok(Value::Array(
                api.jobs()
                    .await?
                    .into_iter()
                    .map(|job| {
                        json!({
                            "id": job.id,
                            "kind": format!("{:?}", job.kind),
                            "state": format!("{:?}", job.state),
                            "phase": job.phase,
                            "current": job.current,
                            "total": job.total,
                            "error": job.error.map(|error| error.message),
                        })
                    })
                    .collect(),
            )),
            Some(JobCommand::Cancel { id }) => {
                api.cancel_job(id).await?;
                Ok(json!({"ok": true}))
            }
            Some(JobCommand::Start { kind }) => {
                let kind = match kind {
                    Job::Scan => api::JobKind::Scan,
                    Job::LibrarySync => api::JobKind::LibrarySync,
                    Job::FavoritesSync => api::JobKind::FavoritesSync,
                    Job::PlaylistSync => api::JobKind::PlaylistSync,
                };
                Ok(json!({"job_id": api.start_job(kind).await?.job_id}))
            }
        },
        _ => Err(ApiError::internal("unhandled playback command")),
    }
}

async fn resolve_target_track_key(
    api: &dyn KopuzApi,
    key: Option<String>,
) -> Result<String, ApiError> {
    if let Some(key) = key {
        return Ok(key);
    }
    let state = api.player_state().await?;
    state
        .track
        .map(|track| track.key)
        .ok_or_else(|| ApiError::not_found("no track is currently playing"))
}

async fn resolve_play_keys(
    api: &dyn KopuzApi,
    keys: Vec<String>,
    search: Option<String>,
) -> Result<Vec<String>, ApiError> {
    if !keys.is_empty() {
        return Ok(keys);
    }
    let Some(query) = search else {
        return Err(ApiError::invalid_input(
            "provide track keys or --search QUERY",
        ));
    };
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err(ApiError::invalid_input("search query cannot be empty"));
    }
    let found = api
        .search(api::SearchRequest {
            query,
            filter: None,
            continuation: None,
        })
        .await?;
    if let Some(first) = found.tracks.into_iter().next() {
        return Ok(vec![first.key]);
    }
    Err(ApiError::not_found("no matching tracks found"))
}

fn format_lrc_timestamp(ms: u64) -> String {
    let total_cs = ms / 10;
    let cs = total_cs % 100;
    let total_secs = total_cs / 100;
    let secs = total_secs % 60;
    let mins = total_secs / 60;
    format!("[{mins:02}:{secs:02}.{cs:02}]")
}

fn format_lyrics(lyrics: &api::LyricsView, synced: bool) -> Option<String> {
    if synced && !lyrics.synced.is_empty() {
        let lines: Vec<String> = lyrics
            .synced
            .iter()
            .map(|line| {
                let text = if !line.text.is_empty() {
                    line.text.clone()
                } else {
                    line.chunks.iter().map(|c| c.text.as_str()).collect()
                };
                format!("{} {text}", format_lrc_timestamp(line.start_ms))
            })
            .collect();
        return Some(lines.join("\n"));
    }
    if !lyrics.synced.is_empty() {
        let lines: Vec<String> = lyrics
            .synced
            .iter()
            .map(|line| {
                if !line.text.is_empty() {
                    line.text.clone()
                } else {
                    line.chunks.iter().map(|c| c.text.as_str()).collect()
                }
            })
            .collect();
        return Some(lines.join("\n"));
    }
    lyrics.plain.clone()
}

async fn find_playlist(api: &dyn KopuzApi, id: &str) -> Result<api::PlaylistInfo, ApiError> {
    api.playlists()
        .await?
        .playlists
        .into_iter()
        .find(|playlist| playlist.id == id)
        .ok_or_else(|| ApiError::not_found("no such playlist"))
}

/// Which of `keys` the library has no track for.
async fn unknown_keys(api: &dyn KopuzApi, keys: &[String]) -> Result<Vec<String>, ApiError> {
    let known: std::collections::HashSet<String> = api
        .tracks_by_keys(keys.to_vec())
        .await?
        .into_iter()
        .map(|track| track.key)
        .collect();
    Ok(keys
        .iter()
        .filter(|key| !known.contains(*key))
        .cloned()
        .collect())
}

/// Refuse keys a playlist would keep but never show; a service judges its own, which the library may not hold.
async fn check_playlist_keys(api: &dyn KopuzApi, keys: &[String]) -> Result<(), ApiError> {
    let on_service = api
        .sources()
        .await?
        .iter()
        .any(|source| source.active && source.capabilities.sync);
    if on_service {
        return Ok(());
    }
    let unknown = unknown_keys(api, keys).await?;
    if unknown.is_empty() {
        return Ok(());
    }
    Err(ApiError::not_found(format!(
        "no track has the key {}",
        unknown.join(", ")
    )))
}

async fn execute_playlist(api: &dyn KopuzApi, command: PlaylistCommand) -> Result<Value, ApiError> {
    match command {
        PlaylistCommand::List => {
            let catalog = api.playlists().await?;
            Ok(Value::Array(
                catalog
                    .playlists
                    .into_iter()
                    .map(|playlist| {
                        json!({
                            "id": playlist.id,
                            "name": playlist.name,
                            "tracks": playlist.track_keys.len(),
                        })
                    })
                    .collect(),
            ))
        }
        PlaylistCommand::Show { id } => {
            let playlist = find_playlist(api, &id).await?;
            let tracks = api.tracks_by_keys(playlist.track_keys.clone()).await?;
            let by_key: std::collections::HashMap<String, api::TrackInfo> = tracks
                .into_iter()
                .map(|track| (track.key.clone(), track))
                .collect();
            Ok(Value::Array(
                playlist
                    .track_keys
                    .iter()
                    .enumerate()
                    .filter_map(|(index, key)| {
                        let track = by_key.get(key)?;
                        let mut row = track_row(track.clone());
                        row["index"] = json!(index);
                        Some(row)
                    })
                    .collect(),
            ))
        }
        PlaylistCommand::Create { name, keys } => {
            check_playlist_keys(api, &keys).await?;
            let id = api.create_playlist(name.clone(), keys).await?;
            Ok(json!({"id": id, "name": name}))
        }
        PlaylistCommand::Rename { id, name } => {
            find_playlist(api, &id).await?;
            api.rename_playlist(id.clone(), name.clone()).await?;
            Ok(json!({"id": id, "name": name}))
        }
        PlaylistCommand::Delete { id } => {
            find_playlist(api, &id).await?;
            api.delete_playlist(id.clone()).await?;
            Ok(json!({"deleted": id}))
        }
        PlaylistCommand::Add { id, keys } => {
            find_playlist(api, &id).await?;
            check_playlist_keys(api, &keys).await?;
            let added = keys.len();
            api.add_playlist_tracks(id.clone(), keys).await?;
            Ok(json!({"id": id, "added": added}))
        }
        PlaylistCommand::Remove { id, index } => {
            api.remove_playlist_track(id.clone(), index).await?;
            Ok(json!({"id": id, "removed_index": index}))
        }
        PlaylistCommand::Play { id, next, append } => {
            let playlist = find_playlist(api, &id).await?;
            if playlist.track_keys.is_empty() {
                return Err(ApiError::invalid_input("playlist is empty"));
            }
            let unknown = unknown_keys(api, &playlist.track_keys).await?.len();
            let count = playlist.track_keys.len() - unknown;
            if count == 0 {
                return Err(ApiError::not_found(
                    "none of the playlist's tracks are in the library",
                ));
            }
            let (mode, start_index) = match (next, append) {
                (true, _) => (api::QueueMode::PlayNext, None),
                (false, true) => (api::QueueMode::Append, None),
                (false, false) => (api::QueueMode::Replace, Some(0)),
            };
            let ack = api
                .set_queue(api::SetQueueRequest {
                    mode,
                    context: api::QueueContext::Playlist { id: playlist.id },
                    start_index,
                    shuffle: None,
                })
                .await?;
            Ok(json!({"revision": ack.rev, "queued": count}))
        }
    }
}

async fn execute_source(
    api: &dyn KopuzApi,
    command: SourceCommand,
    input: Option<String>,
) -> Result<Value, ApiError> {
    match command {
        SourceCommand::List => Ok(Value::Array(
            api.sources().await?.into_iter().map(source_row).collect(),
        )),
        SourceCommand::Add {
            service,
            name,
            url,
            mut fields,
            secret_stdin,
            activate,
        } => {
            if let Some(url) = url {
                if fields.iter().any(|field| field.key == "url") {
                    return Err(ApiError::invalid_input(
                        "use either --url or --field url=VALUE",
                    ));
                }
                fields.push(FieldValue::new("url", url));
            }
            let offered = api
                .services()
                .await?
                .into_iter()
                .find(|entry| entry.id == service)
                .ok_or_else(|| ApiError::not_found("no such service; use kopuzctl services"))?;
            let mut seen = std::collections::HashSet::new();
            for field in &mut fields {
                let spec = offered
                    .fields
                    .iter()
                    .find(|spec| spec.key == field.key)
                    .ok_or_else(|| {
                        ApiError::invalid_input(format!("unknown setup field: {}", field.key))
                    })?;
                if matches!(spec.kind, api::FieldKind::Secret) {
                    return Err(ApiError::invalid_input(
                        "use --secret-stdin for secret fields",
                    ));
                }
                if !seen.insert(field.key.clone()) {
                    return Err(ApiError::invalid_input("duplicate setup field"));
                }
                if matches!(spec.kind, api::FieldKind::Directories) {
                    field.value = directories_value(&field.key, &field.value)?;
                }
            }
            let mut secrets = Vec::new();
            if let Some(key) = secret_stdin {
                if !offered
                    .fields
                    .iter()
                    .any(|field| field.key == key && matches!(field.kind, api::FieldKind::Secret))
                {
                    return Err(ApiError::invalid_input(
                        "this service has no such secret field",
                    ));
                }
                secrets.push(FieldValue::new(key, secret(input)?));
            }
            for field in offered.fields {
                if !seen.contains(&field.key)
                    && !matches!(field.kind, api::FieldKind::Secret | api::FieldKind::Note)
                    && let Some(value) = field.value
                {
                    fields.push(FieldValue::new(field.key, value));
                }
            }
            let source = api
                .upsert_source(api::SourceDraft {
                    id: None,
                    name,
                    service,
                    values: fields,
                    secrets,
                })
                .await?;
            let source = if activate {
                api.switch_source(source.id).await?
            } else {
                source
            };
            Ok(source_row(source))
        }
        SourceCommand::Login { id, username, .. } => {
            let source = if let Some(username) = username {
                api.login_source(api::SourceLoginRequest {
                    server_id: id,
                    username,
                    password: secret(input)?,
                })
                .await?
            } else {
                api.authenticate_source(id).await?
            };
            Ok(source_row(source))
        }
        SourceCommand::Token { id, user_id, .. } => Ok(source_row(
            api.provision_credentials(api::CredentialProvision {
                server_id: id,
                secret: secret(input)?,
                user_id,
                browser: None,
            })
            .await?,
        )),
        SourceCommand::Use { id } => Ok(source_row(api.switch_source(id).await?)),
        SourceCommand::Check { id } => {
            Ok(json!({"state": format!("{:?}", api.validate_source(id).await?).to_lowercase()}))
        }
        SourceCommand::Logout { id } => {
            api.clear_credentials(id).await?;
            Ok(json!({"ok": true}))
        }
        SourceCommand::Remove { id } => {
            api.delete_source(id).await?;
            Ok(json!({"ok": true}))
        }
    }
}

fn cell(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    };
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

pub fn write_output(mut output: impl Write, value: &Value, json: bool) -> io::Result<()> {
    if json {
        return writeln!(output, "{value}");
    }
    match value {
        Value::Array(rows) if rows.is_empty() => writeln!(output, "No entries."),
        Value::Array(rows) => {
            let Some(first) = rows[0].as_object() else {
                return writeln!(output, "{value}");
            };
            let keys: Vec<_> = first.keys().collect();
            writeln!(
                output,
                "{}",
                keys.iter()
                    .map(|key| key.to_uppercase())
                    .collect::<Vec<_>>()
                    .join("\t")
            )?;
            for row in rows {
                writeln!(
                    output,
                    "{}",
                    keys.iter()
                        .map(|key| cell(&row[key.as_str()]))
                        .collect::<Vec<_>>()
                        .join("\t")
                )?;
            }
            Ok(())
        }
        Value::Object(row) => {
            for (key, value) in row {
                if key == "lyrics"
                    && let Value::String(text) = value
                {
                    writeln!(output, "{key}:")?;
                    for line in text.lines() {
                        let safe: String = line
                            .chars()
                            .flat_map(|c| {
                                if c.is_control() {
                                    c.escape_default().collect::<Vec<_>>()
                                } else {
                                    vec![c]
                                }
                            })
                            .collect();
                        writeln!(output, "{safe}")?;
                    }
                } else {
                    writeln!(output, "{key}: {}", cell(value))?;
                }
            }
            Ok(())
        }
        other => writeln!(output, "{}", cell(other)),
    }
}

fn parse_speed(text: &str) -> Result<f32, String> {
    let speed: f32 = text
        .parse()
        .map_err(|_| format!("{text} is not a number"))?;
    match (0.5..=2.0).contains(&speed) {
        true => Ok(speed),
        false => Err("speed must be between 0.5 and 2.0".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_input_preserves_spaces_but_strips_a_line_ending() {
        assert_eq!(read_secret(&b"  secret  \r\n"[..]).unwrap(), "  secret  ");
        assert!(read_secret(&b"\n"[..]).is_err());
        assert!(read_secret(&vec![b'x'; 65_537][..]).is_err());
    }

    #[test]
    fn invalid_options_fail_before_connecting() {
        for args in [
            vec!["kopuzctl", "volume", "101"],
            vec!["kopuzctl", "source", "login", "id", "--password-stdin"],
            vec!["kopuzctl", "queue", "--limit", "0"],
            vec!["kopuzctl", "play", "--next", "--append", "a"],
            vec!["kopuzctl", "play", "--search", "bach", "a"],
            vec!["kopuzctl", "like", "--unlike", "--toggle"],
            vec!["kopuzctl", "playlist", "add", "pl-1"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
        for valid in [
            vec!["kopuzctl", "--address", "localhost:9000", "status"],
            vec!["kopuzctl", "play", "--next", "a", "b"],
            vec!["kopuzctl", "play", "--search", "daft punk"],
            vec!["kopuzctl", "play-next", "--search", "daft punk"],
            vec!["kopuzctl", "watch", "--position"],
            vec!["kopuzctl", "completions", "bash"],
            vec!["kopuzctl", "completions", "zsh"],
            vec!["kopuzctl", "completions", "fish"],
            vec!["kopuzctl", "completions", "powershell"],
            vec!["kopuzctl", "lyrics", "--synced"],
            vec!["kopuzctl", "like", "--toggle"],
            vec!["kopuzctl", "shuffle", "on"],
            vec!["kopuzctl", "repeat", "track"],
            vec!["kopuzctl", "playlist", "list"],
            vec!["kopuzctl", "playlist", "create", "Roadtrip", "k1", "k2"],
            vec!["kopuzctl", "playlist", "remove", "pl-1", "0"],
            vec!["kopuzctl", "playlist", "play", "pl-1", "--next"],
        ] {
            assert!(Cli::try_parse_from(&valid).is_ok(), "failed: {valid:?}");
        }
        assert_eq!(
            Cli::try_parse_from(["kopuzctl", "--help"])
                .err()
                .unwrap()
                .kind(),
            clap::error::ErrorKind::DisplayHelp
        );
    }

    #[test]
    fn shell_completions_cover_all_four_shells() {
        for (shell, marker) in [
            (Shell::Bash, "complete -F _kopuzctl"),
            (Shell::Zsh, "#compdef kopuzctl"),
            (Shell::Fish, "complete -c kopuzctl"),
            (Shell::PowerShell, "Register-ArgumentCompleter"),
        ] {
            let mut buf = Vec::new();
            write_completions(shell, &mut buf).expect("generate completions");
            let script = String::from_utf8(buf).expect("utf-8");
            assert!(script.contains(marker), "missing {marker} in {shell:?}");
            assert!(script.contains("watch"));
            assert!(script.contains("playlist"));
            assert!(script.contains("completions"));
            assert!(script.contains("append"), "nested flags in {shell:?}");
            if shell != Shell::PowerShell {
                assert!(script.contains("favorites-sync"), "choices in {shell:?}");
            }
        }
    }

    #[test]
    fn watch_event_formats_player_and_position_events_as_json() {
        let pos_event = api::ApiEvent::PlayerPosition {
            token: 7,
            position_ms: 12_340,
            at_ms: 100,
            playing: true,
        };
        assert!(watch::event_json(&pos_event, false).is_none());
        let emitted = watch::event_json(&pos_event, true).expect("position emitted");
        assert_eq!(emitted["event"], "player_position");
        assert_eq!(emitted["position_ms"], 12_340);

        let queue_event = api::ApiEvent::QueueChanged {
            rev: 5,
            length: 12,
            index: Some(3),
        };
        let emitted = watch::event_json(&queue_event, false).expect("queue emitted");
        assert_eq!(emitted["event"], "queue_changed");
        assert_eq!(emitted["queue_length"], 12);
    }

    #[test]
    fn lyrics_formatter_supports_lrc_and_plain() {
        let view = api::LyricsView {
            plain: Some("fallback".into()),
            synced: vec![api::LyricLineView {
                start_ms: 65_430,
                end_ms: None,
                text: "Hello world".into(),
                chunks: Vec::new(),
                parent_line_index: None,
                background: false,
                opposite_turn: false,
                romanized: None,
            }],
            plain_romanized: Vec::new(),
        };
        assert_eq!(
            format_lyrics(&view, true).as_deref(),
            Some("[01:05.43] Hello world")
        );
        assert_eq!(format_lyrics(&view, false).as_deref(), Some("Hello world"));
    }

    #[test]
    fn a_folder_field_takes_a_plain_path_or_a_json_list() {
        let decoded = |raw: &str| {
            directories_value("directories", raw).map(|value| api::decode_directories(&value))
        };
        assert_eq!(decoded("/music").unwrap(), vec!["/music"]);
        assert_eq!(decoded("/my music, live").unwrap(), vec!["/my music, live"]);
        assert_eq!(
            decoded(r#"["/a", "/b"]"#).unwrap(),
            vec!["/a".to_string(), "/b".to_string()]
        );
        let error = decoded("[/a").unwrap_err();
        assert_eq!(error.code, api::ErrorCode::InvalidInput);
        assert!(
            error.message.contains("JSON list of paths"),
            "{}",
            error.message
        );
    }

    #[test]
    fn output_escapes_terminal_controls_and_keeps_json_lossless() {
        let value = json!({"name": "a\n\u{1b}[31m"});
        let mut human = Vec::new();
        write_output(&mut human, &value, false).unwrap();
        assert!(!human.contains(&27));
        assert_eq!(human.iter().filter(|byte| **byte == b'\n').count(), 1);
        let mut machine = Vec::new();
        write_output(&mut machine, &value, true).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&machine).unwrap(), value);
    }
}
