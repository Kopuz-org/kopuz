//! Stay Awake: keeps the computer awake while playing, and the display during focused fullscreen.

use gpui_kit::{App, Global};
use store::{Chrome, ConfigModel, PlayerModel};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    #[default]
    Off,
    System,
    Display,
}

struct Inhibitor {
    mode: Mode,
    fullscreen_active: bool,
    backend: platform::Backend,
}

impl Global for Inhibitor {}

pub fn init(cx: &mut App) {
    cx.set_global(Inhibitor {
        mode: Mode::Off,
        fullscreen_active: false,
        backend: platform::Backend::new(),
    });
    let config = ConfigModel::global(cx);
    let player = PlayerModel::global(cx);
    cx.observe(&config, |_, cx| sync(cx)).detach();
    cx.observe(&player, |_, cx| sync(cx)).detach();
    cx.on_window_closed(|cx, _| {
        if crate::main_window(cx).is_none() {
            cx.global_mut::<Inhibitor>().fullscreen_active = false;
        }
        sync(cx);
    })
    .detach();
    cx.on_app_quit(|cx| {
        apply(Mode::Off, cx);
        async {}
    })
    .detach();
    sync(cx);
}

fn desired_mode(stay_awake: bool, playing: bool, fullscreen: bool) -> Mode {
    if !stay_awake || !playing {
        return Mode::Off;
    }
    if fullscreen {
        Mode::Display
    } else {
        Mode::System
    }
}

/// Follow what the setting, the player and a player on another display ask for.
pub(crate) fn sync(cx: &mut App) {
    let stay_awake = ConfigModel::global(cx).read(cx).config().system.stay_awake;
    let playing = PlayerModel::global(cx).read(cx).is_playing();
    let fullscreen = cx.global::<Inhibitor>().fullscreen_active || now_playing::stage_is_open(cx);
    apply(desired_mode(stay_awake, playing, fullscreen), cx);
}

/// Follow the main window: focused, and fullscreen itself or showing the fullscreen player.
pub(crate) fn sync_window(window: &gpui_kit::Window, cx: &mut App) {
    // The window opens before `init` runs.
    if !cx.has_global::<Inhibitor>() {
        return;
    }
    let fullscreen = window.is_window_active()
        && (window.is_fullscreen() || Chrome::global(cx).read(cx).is_sheet_open());
    cx.global_mut::<Inhibitor>().fullscreen_active = fullscreen;
    sync(cx);
}

fn apply(next: Mode, cx: &mut App) {
    let inhibitor = cx.global_mut::<Inhibitor>();
    if inhibitor.mode == next {
        return;
    }
    inhibitor.mode = next;
    inhibitor.backend.set(next);
}

#[cfg(target_os = "linux")]
mod platform {
    use super::Mode;
    use std::collections::HashMap;
    use std::sync::mpsc;

    pub(super) struct Backend {
        tx: Option<mpsc::Sender<Mode>>,
        worker: Option<std::thread::JoinHandle<()>>,
    }

    impl Backend {
        pub(super) fn new() -> Self {
            let (tx, rx) = mpsc::channel::<Mode>();
            let worker = std::thread::Builder::new()
                .name("kopuz-inhibit".into())
                .spawn(move || worker(rx))
                .ok();
            Self {
                tx: Some(tx),
                worker,
            }
        }

        pub(super) fn set(&mut self, mode: Mode) {
            if let Some(tx) = &self.tx {
                let _ = tx.send(mode);
            }
        }
    }

    impl Drop for Backend {
        fn drop(&mut self) {
            self.tx.take();
            if let Some(handle) = self.worker.take() {
                let _ = handle.join();
            }
        }
    }

    const PORTAL_PATIENCE: std::time::Duration = std::time::Duration::from_secs(2);

    enum Hold {
        Portal(zbus::zvariant::OwnedObjectPath),
        Gnome(u32),
        ScreenSaver(u32),
        Logind(zbus::zvariant::OwnedFd),
    }

    fn worker(rx: mpsc::Receiver<Mode>) {
        let mut conn: Option<zbus::blocking::Connection> = None;
        let mut holds: Vec<Hold> = Vec::new();
        while let Ok(mut desired) = rx.recv() {
            while let Ok(newer) = rx.try_recv() {
                desired = newer;
            }
            if let Some(c) = &conn {
                holds.drain(..).for_each(|hold| release(c, hold));
            }
            if desired == Mode::Off {
                continue;
            }
            if conn.is_none() {
                conn = crate::portal::session()
                    .inspect_err(
                        |error| tracing::warn!(%error, "could not keep the computer awake"),
                    )
                    .ok();
            }
            if let Some(c) = &conn {
                holds = acquire(c, desired);
            }
        }
        if let Some(c) = &conn {
            holds.into_iter().for_each(|hold| release(c, hold));
        }
    }

    fn acquire(conn: &zbus::blocking::Connection, mode: Mode) -> Vec<Hold> {
        let app = config::flavor::Flavor::current().display_name();
        let reason = i18n::t("stay_awake");
        let display = mode == Mode::Display;
        // The portal and GNOME share these: 4 stops suspend, 8 stops the display going idle.
        let flags: u32 = if display { 4 | 8 } else { 4 };
        let mut options: HashMap<&'static str, zbus::zvariant::Value<'static>> = HashMap::new();
        options.insert("reason", zbus::zvariant::Value::from(reason.clone()));
        // Only a refusal moves on to the next service: a portal that never reports still holds.
        if let Ok((handle, outcome)) = crate::portal::request(
            conn,
            "org.freedesktop.portal.Inhibit",
            "Inhibit",
            options,
            |options| ("", flags, options),
            PORTAL_PATIENCE,
        ) && outcome.is_none_or(|(code, _)| code == 0)
        {
            return vec![Hold::Portal(handle)];
        }
        if let Ok(reply) = conn.call_method(
            Some("org.gnome.SessionManager"),
            "/org/gnome/SessionManager",
            Some("org.gnome.SessionManager"),
            "Inhibit",
            &(app, 0u32, &reason, flags),
        ) && let Ok(cookie) = reply.body().deserialize::<u32>()
        {
            return vec![Hold::Gnome(cookie)];
        }

        let mut holds = Vec::new();
        match logind(app, &reason, if display { "sleep:idle" } else { "sleep" }) {
            Ok(lock) => holds.push(Hold::Logind(lock)),
            Err(error) => tracing::warn!(%error, "nothing here can keep the computer awake"),
        }
        // Outside GNOME and KDE the display is blanked by an idle daemon, which listens here.
        if display
            && let Ok(reply) = conn.call_method(
                Some("org.freedesktop.ScreenSaver"),
                "/ScreenSaver",
                Some("org.freedesktop.ScreenSaver"),
                "Inhibit",
                &(app, &reason),
            )
            && let Ok(cookie) = reply.body().deserialize::<u32>()
        {
            holds.push(Hold::ScreenSaver(cookie));
        }
        holds
    }

    fn logind(app: &str, reason: &str, what: &str) -> zbus::Result<zbus::zvariant::OwnedFd> {
        zbus::blocking::connection::Builder::system()?
            .method_timeout(crate::portal::CALL_TIMEOUT)
            .build()?
            .call_method(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1",
                Some("org.freedesktop.login1.Manager"),
                "Inhibit",
                &(what, app, reason, "block"),
            )?
            .body()
            .deserialize()
    }

    fn release(conn: &zbus::blocking::Connection, hold: Hold) {
        match hold {
            Hold::Logind(lock) => drop(lock),
            Hold::Portal(path) => {
                let _ = conn.call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    path,
                    Some("org.freedesktop.portal.Request"),
                    "Close",
                    &(),
                );
            }
            Hold::Gnome(cookie) => {
                let _ = conn.call_method(
                    Some("org.gnome.SessionManager"),
                    "/org/gnome/SessionManager",
                    Some("org.gnome.SessionManager"),
                    "Uninhibit",
                    &(cookie,),
                );
            }
            Hold::ScreenSaver(cookie) => {
                let _ = conn.call_method(
                    Some("org.freedesktop.ScreenSaver"),
                    "/ScreenSaver",
                    Some("org.freedesktop.ScreenSaver"),
                    "UnInhibit",
                    &(cookie,),
                );
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::Mode;
    use std::process::{Child, Command};

    pub(super) struct Backend {
        child: Option<Child>,
    }

    impl Backend {
        pub(super) fn new() -> Self {
            Self { child: None }
        }

        pub(super) fn set(&mut self, mode: Mode) {
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            let flag = match mode {
                Mode::Off => return,
                Mode::System => "-i",
                Mode::Display => "-di",
            };
            let pid = std::process::id().to_string();
            match Command::new("caffeinate").args([flag, "-w", &pid]).spawn() {
                Ok(child) => self.child = Some(child),
                Err(error) => tracing::debug!(%error, "could not start caffeinate"),
            }
        }
    }

    impl Drop for Backend {
        fn drop(&mut self) {
            self.set(Mode::Off);
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::Mode;
    use windows::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };

    pub(super) struct Backend;

    impl Backend {
        pub(super) fn new() -> Self {
            Self
        }

        pub(super) fn set(&mut self, mode: Mode) {
            let flags = match mode {
                Mode::Off => ES_CONTINUOUS,
                Mode::System => ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
                Mode::Display => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
            };
            // SAFETY: SetThreadExecutionState is a thread-safe Win32 call taking a bitmask.
            unsafe {
                SetThreadExecutionState(flags);
            }
        }
    }

    impl Drop for Backend {
        fn drop(&mut self) {
            self.set(Mode::Off);
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod platform {
    use super::Mode;

    pub(super) struct Backend;

    impl Backend {
        pub(super) fn new() -> Self {
            Self
        }

        pub(super) fn set(&mut self, _mode: Mode) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inhibit_mode_follows_setting_playback_and_fullscreen() {
        assert_eq!(desired_mode(false, true, true), Mode::Off);
        assert_eq!(desired_mode(true, false, true), Mode::Off);
        assert_eq!(desired_mode(true, true, false), Mode::System);
        assert_eq!(desired_mode(true, true, true), Mode::Display);
    }
}
