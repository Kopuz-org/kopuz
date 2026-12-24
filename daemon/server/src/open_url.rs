//! Opens a page in the person's default browser.

use std::process::Command;

/// kopuzd names its own audio stream with these; a browser that inherits them plays under Kopuz's name.
pub const AUDIO_STREAM_VARS: [&str; 5] = [
    "PULSE_PROP_OVERRIDE_application.name",
    "PULSE_PROP_application.icon_name",
    "PULSE_PROP_media.role",
    "PIPEWIRE_PROPS",
    "PIPEWIRE_ALSA",
];

pub(crate) fn drop_audio_stream_vars(command: &mut Command) {
    for var in AUDIO_STREAM_VARS {
        command.env_remove(var);
    }
}

pub fn open_url(url: &str) -> std::io::Result<()> {
    // webbrowser offers no way to change the environment of what it starts.
    #[cfg(target_os = "linux")]
    if opener(std::env::var("BROWSER").ok().as_deref(), url).is_some_and(started) {
        return Ok(());
    }
    webbrowser::open(url)
}

/// The command in `$BROWSER`, or xdg-open without one. A list or a `%` pattern is left to webbrowser.
#[cfg(target_os = "linux")]
fn opener(browser: Option<&str>, url: &str) -> Option<Command> {
    let line = browser
        .filter(|line| !line.trim().is_empty())
        .unwrap_or("xdg-open");
    if line.contains([':', '%']) {
        return None;
    }
    let mut words = line.split_whitespace();
    let mut command = Command::new(words.next()?);
    command.args(words).arg(url);
    drop_audio_stream_vars(&mut command);
    Some(command)
}

#[cfg(target_os = "linux")]
fn started(mut command: Command) -> bool {
    use std::process::Stdio;
    use std::time::Duration;

    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    // A failure shows within a moment, but a command that becomes the browser lasts as long as it does.
    for _ in 0..20 {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return true,
        }
    }
    std::thread::spawn(move || child.wait());
    true
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::cookies::browser::{BrowserBin, browser_command_with};

    #[test]
    fn a_started_browser_does_not_inherit_the_stream_name() {
        let page = "https://example.test/";
        let signin = browser_command_with(&BrowserBin::Path("firefox".into()), false);
        let default = opener(None, page).expect("xdg-open");
        let chosen = opener(Some("firefox --new-tab"), page).expect("firefox");
        for command in [signin.as_std(), &default, &chosen] {
            for var in AUDIO_STREAM_VARS {
                assert!(
                    command
                        .get_envs()
                        .any(|(key, value)| key == var && value.is_none())
                );
            }
        }
    }

    #[test]
    fn the_browser_variable_picks_the_opener() {
        let words = |browser| {
            let command = opener(browser, "page:%s")?;
            let words = std::iter::once(command.get_program()).chain(command.get_args());
            Some(
                words
                    .map(|word| word.to_string_lossy().into_owned())
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(words(None).unwrap(), ["xdg-open", "page:%s"]);
        assert_eq!(words(Some(" ")).unwrap(), ["xdg-open", "page:%s"]);
        assert_eq!(
            words(Some("firefox --new-tab")).unwrap(),
            ["firefox", "--new-tab", "page:%s"]
        );
        assert_eq!(words(Some("firefox:w3m")), None);
        assert_eq!(words(Some("firefox %s")), None);
    }
}
