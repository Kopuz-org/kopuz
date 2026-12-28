//! Headless Kopuz daemon: a core from `daemon::boot`, served on a socket
//! and, with `--listen`, on a TCP port.

use std::path::PathBuf;
use std::process::ExitCode;

use config::flavor::Flavor;
use kopuzd::ServeArgs;
use kopuzd::identity::{AppIdentity, validate_app_id};

const USAGE: &str = "\
usage: kopuzd [options]

  --socket <path>        socket (named pipe on Windows) to serve on
  --listen <ip>:<port>   also serve on a TCP port
  --db-path <file>       library database to open
  --exit-with-app        exit once no app has been connected for 15 seconds
                         and nothing is playing; how an app starts its own
  --offline              start in offline mode: only downloads and cached
                         songs list and play, until a frontend leaves it
  --app-id <id>          the app this daemon plays for: the AppUserModelID
                         the Windows media flyout and notifications show,
                         the MPRIS desktop entry on Linux; defaults to
                         $KOPUZ_APP_ID, else Kopuz's own
  --app-name <name>      display name for the app id (Windows flyout,
                         MPRIS identity)
  --app-icon <path>      .ico or .png registered for the app id (Windows)
  -h, --help             show this help";

#[derive(Debug)]
enum ParseOutcome {
    Run(ServeArgs),
    Help(&'static str),
}

fn parse_args(
    argv: impl IntoIterator<Item = String>,
    env_app_id: Option<String>,
) -> Result<ParseOutcome, String> {
    let mut args = ServeArgs::default();
    let mut app_id = None;
    let mut app_name = None;
    let mut app_icon = None;
    if let Some(id) = env_app_id.filter(|id| !id.is_empty()) {
        validate_app_id(&id).map_err(|error| format!("KOPUZ_APP_ID: {error}"))?;
        app_id = Some(id);
    }
    let mut iter = argv.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--socket" => {
                args.socket = Some(PathBuf::from(
                    iter.next().ok_or("--socket requires a path")?,
                ));
            }
            "--listen" => {
                let address = iter.next().ok_or("--listen requires an <ip>:<port>")?;
                args.listen = Some(
                    address
                        .parse()
                        .map_err(|error| format!("--listen {address}: {error}"))?,
                );
            }
            "--db-path" => {
                args.db_path = Some(iter.next().ok_or("--db-path requires a path")?);
            }
            "--app-id" => {
                let id = iter.next().ok_or("--app-id requires an id")?;
                validate_app_id(&id)?;
                app_id = Some(id);
            }
            "--app-name" => {
                app_name = Some(iter.next().ok_or("--app-name requires a name")?);
            }
            "--app-icon" => {
                let icon = iter.next().ok_or("--app-icon requires a path")?;
                // The shell resolves IconUri on its own, not from our cwd.
                app_icon = Some(
                    std::path::absolute(&icon)
                        .map_err(|error| format!("--app-icon {icon}: {error}"))?,
                );
            }
            "--offline" => args.offline = true,
            "--exit-with-app" => args.exit_with_app = true,
            "--help" | "-h" => return Ok(ParseOutcome::Help(USAGE)),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    args.identity = match app_id {
        Some(id) => Some(AppIdentity {
            id,
            name: app_name,
            icon: app_icon,
        }),
        None if app_name.is_some() || app_icon.is_some() => {
            return Err("--app-name and --app-icon need an app id".to_string());
        }
        None => flavor_identity(Flavor::current()),
    };
    Ok(ParseOutcome::Run(args))
}

/// Kopuz Nightly names itself; the stable daemon keeps the identity it has always had.
fn flavor_identity(flavor: Flavor) -> Option<AppIdentity> {
    (flavor == Flavor::Nightly).then(|| AppIdentity {
        id: flavor.app_id().to_string(),
        name: Some(flavor.display_name().to_string()),
        icon: None,
    })
}

/// macOS starts an app's children at 256 open files, which a library's worth of
/// cover fetches, the database and the plugin watcher can use up together.
#[cfg(target_os = "macos")]
fn raise_open_file_limit() {
    const WANTED: libc::rlim_t = 4096;
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit and setrlimit only read and write the struct passed in.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return;
    }
    let target = WANTED.min(limit.rlim_max);
    if limit.rlim_cur >= target {
        return;
    }
    let previous = limit.rlim_cur;
    limit.rlim_cur = target;
    // SAFETY: as above.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) } == 0 {
        tracing::debug!(previous, target, "raised the open file limit");
    } else {
        tracing::warn!(
            previous,
            target,
            error = %std::io::Error::last_os_error(),
            "could not raise the open file limit"
        );
    }
}

/// The SPA dictionary that names the daemon and its audio stream to PipeWire.
#[cfg(any(target_os = "linux", test))]
fn pipewire_props(app_name: &str, icon_name: &str) -> String {
    let escape = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "{{ application.name = \"{0}\" application.icon-name = \"{1}\" media.name = \"{0}\" media.role = \"Music\" }}",
        escape(app_name),
        escape(icon_name)
    )
}

/// The environment that names the daemon in mixers ("Kopuz" + app icon + music role)
/// instead of the ALSA plugins' generic label.
#[cfg(any(target_os = "linux", test))]
fn audio_stream_vars(identity: Option<&AppIdentity>) -> [(&'static str, String); 5] {
    let flavor = Flavor::current();
    let app_name = identity
        .and_then(|id| id.name.as_deref())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| flavor.display_name());
    let icon_name = identity
        .map(|id| id.id.as_str())
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| flavor.app_id());
    let pw_props = pipewire_props(app_name, icon_name);
    [
        ("PULSE_PROP_OVERRIDE_application.name", app_name.to_string()),
        ("PULSE_PROP_application.icon_name", icon_name.to_string()),
        ("PULSE_PROP_media.role", "music".to_string()),
        ("PIPEWIRE_PROPS", pw_props.clone()),
        ("PIPEWIRE_ALSA", pw_props),
    ]
}

/// Runs once while single-threaded, before logging or Tokio spawns any threads.
#[cfg(target_os = "linux")]
fn apply_linux_audio_stream_props(identity: Option<&AppIdentity>) {
    for (key, value) in audio_stream_vars(identity) {
        if std::env::var_os(key).is_none() {
            unsafe {
                std::env::set_var(key, value);
            }
        }
    }
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1), std::env::var("KOPUZ_APP_ID").ok()) {
        Ok(ParseOutcome::Run(args)) => args,
        Ok(ParseOutcome::Help(usage)) => {
            use std::io::Write;
            let _ = writeln!(std::io::stdout(), "{usage}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            let _log_guard = kopuzd::init_logging();
            tracing::error!("{message}");
            return ExitCode::FAILURE;
        }
    };

    #[cfg(target_os = "linux")]
    apply_linux_audio_stream_props(args.identity.as_ref());
    let _log_guard = kopuzd::init_logging();
    #[cfg(target_os = "macos")]
    raise_open_file_limit();

    match kopuzd::block_on_run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "kopuzd exited with an error");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(argv: &[&str], env: Option<&str>) -> Result<ServeArgs, String> {
        match parse_args(
            argv.iter().map(|arg| arg.to_string()),
            env.map(str::to_string),
        )? {
            ParseOutcome::Run(args) => Ok(args),
            ParseOutcome::Help(usage) => Err(usage.to_string()),
        }
    }

    fn parse_help(argv: &[&str]) -> &'static str {
        match parse_args(argv.iter().map(|arg| arg.to_string()), None) {
            Ok(ParseOutcome::Help(usage)) => usage,
            other => panic!("expected Help outcome, got {other:?}"),
        }
    }

    #[test]
    fn no_app_id_falls_back_to_the_flavour_identity() {
        let own = flavor_identity(Flavor::current());
        assert_eq!(parse(&[], None).unwrap().identity, own);
        assert_eq!(parse(&[], Some("")).unwrap().identity, own);
    }

    #[test]
    fn only_kopuz_nightly_names_itself_by_default() {
        assert_eq!(flavor_identity(Flavor::Stable), None);
        let nightly = flavor_identity(Flavor::Nightly).unwrap();
        assert_eq!(nightly.id, "moe.kopuz.kopuz.nightly");
        assert_eq!(nightly.name.as_deref(), Some("Kopuz Nightly"));
    }

    #[test]
    fn pipewire_props_escape_quotes() {
        assert_eq!(
            pipewire_props("Kopuz", "moe.kopuz.kopuz"),
            r#"{ application.name = "Kopuz" application.icon-name = "moe.kopuz.kopuz" media.name = "Kopuz" media.role = "Music" }"#
        );
        assert_eq!(
            pipewire_props("My \"Player\"", "app.id"),
            r#"{ application.name = "My \"Player\"" application.icon-name = "app.id" media.name = "My \"Player\"" media.role = "Music" }"#
        );
    }

    #[test]
    fn a_browser_kopuzd_opens_gets_none_of_the_stream_vars() {
        let vars = audio_stream_vars(None).map(|(key, _)| key);
        assert_eq!(vars, server::open_url::AUDIO_STREAM_VARS);
    }

    #[test]
    fn app_id_flag_beats_env() {
        let id = |args: ServeArgs| args.identity.unwrap().id;
        assert_eq!(id(parse(&[], Some("env.id")).unwrap()), "env.id");
        assert_eq!(
            id(parse(&["--app-id", "flag.id"], Some("env.id")).unwrap()),
            "flag.id"
        );
    }

    #[test]
    fn app_name_and_icon_are_taken() {
        let args = parse(
            &[
                "--app-id",
                "a.b",
                "--app-name",
                "Formal Music",
                "--app-icon",
                "icon.ico",
            ],
            None,
        )
        .unwrap();
        let identity = args.identity.unwrap();
        assert_eq!(identity.name.as_deref(), Some("Formal Music"));
        let icon = identity.icon.unwrap();
        assert!(icon.is_absolute());
        assert!(icon.ends_with("icon.ico"));
    }

    #[test]
    fn bad_app_ids_are_refused() {
        assert!(parse(&["--app-id"], None).is_err());
        assert!(parse(&["--app-id", "has space"], None).is_err());
        assert!(parse(&[], Some(r"a\b")).is_err());
        assert!(parse(&["--app-name"], None).is_err());
        assert!(parse(&["--app-name", "Kopuz"], None).is_err());
        assert!(parse(&["--app-icon", "icon.ico"], None).is_err());
    }

    #[test]
    fn offline_is_off_unless_asked_for() {
        assert!(!parse(&[], None).unwrap().offline);
        assert!(parse(&["--offline"], None).unwrap().offline);
        assert!(parse_help(&["--help"]).contains("--offline"));
    }

    #[test]
    fn only_an_app_started_daemon_exits_with_it() {
        assert!(!parse(&[], None).unwrap().exit_with_app);
        assert!(parse(&["--exit-with-app"], None).unwrap().exit_with_app);
        assert!(parse_help(&["--help"]).contains("--exit-with-app"));
    }

    #[test]
    fn help_lists_the_identity_flags() {
        let usage = parse_help(&["--help"]);
        for flag in ["--app-id", "--app-name", "--app-icon", "KOPUZ_APP_ID"] {
            assert!(usage.contains(flag), "{flag} missing from --help");
        }
        assert_eq!(parse_help(&["-h"]), usage);
    }
}
