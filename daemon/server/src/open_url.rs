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
    if std::env::var_os("BROWSER").is_none() && xdg_open(url) {
        return Ok(());
    }
    webbrowser::open(url)
}

#[cfg(target_os = "linux")]
fn xdg_open(url: &str) -> bool {
    use std::process::Stdio;
    use std::time::Duration;

    let mut command = Command::new("xdg-open");
    command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    drop_audio_stream_vars(&mut command);
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    // A failure shows within a moment, but outside a desktop session xdg-open lasts as long as the browser.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_started_browser_does_not_inherit_the_stream_name() {
        let mut command = Command::new("true");
        drop_audio_stream_vars(&mut command);
        for var in AUDIO_STREAM_VARS {
            assert!(
                command
                    .get_envs()
                    .any(|(key, value)| key == var && value.is_none())
            );
        }
    }
}
