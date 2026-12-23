//! Stay Awake / sleep inhibitor: keeps the computer awake while playing (and the display
//! awake during focused fullscreen playback) when `system.stay_awake` is enabled.

use gpui_kit::{App, Global};
use store::{ConfigModel, PlayerModel};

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
        if crate::main_window(cx).is_none() && cx.has_global::<Inhibitor>() {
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

pub(crate) fn sync(cx: &mut App) {
    let stay_awake = ConfigModel::global(cx).read(cx).config().system.stay_awake;
    let playing = PlayerModel::global(cx).read(cx).is_playing();
    let fullscreen = cx
        .try_global::<Inhibitor>()
        .is_some_and(|inhibitor| inhibitor.fullscreen_active);
    apply(desired_mode(stay_awake, playing, fullscreen), cx);
}

/// Sync directly from a window callback without re-entering `WindowHandle::update`.
pub(crate) fn sync_window(window: &gpui_kit::Window, cx: &mut App) {
    let stay_awake = ConfigModel::global(cx).read(cx).config().system.stay_awake;
    let playing = PlayerModel::global(cx).read(cx).is_playing();
    let fullscreen = window.is_window_active() && window.is_fullscreen();
    if cx.has_global::<Inhibitor>() {
        cx.global_mut::<Inhibitor>().fullscreen_active = fullscreen;
    }
    apply(desired_mode(stay_awake, playing, fullscreen), cx);
}

fn apply(next: Mode, cx: &mut App) {
    if !cx.has_global::<Inhibitor>() {
        return;
    }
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
    }

    fn worker(rx: mpsc::Receiver<Mode>) {
        let mut conn: Option<zbus::blocking::Connection> = None;
        let mut hold: Option<Hold> = None;
        while let Ok(mut desired) = rx.recv() {
            while let Ok(newer) = rx.try_recv() {
                desired = newer;
            }
            if let (Some(c), Some(prev)) = (&conn, hold.take()) {
                release(c, prev);
            }
            if desired == Mode::Off {
                continue;
            }
            if conn.is_none() {
                conn = crate::portal::session().ok();
            }
            if let Some(c) = &conn {
                hold = acquire(c, desired);
            }
        }
        if let (Some(c), Some(prev)) = (&conn, hold.take()) {
            release(c, prev);
        }
    }

    fn acquire(conn: &zbus::blocking::Connection, mode: Mode) -> Option<Hold> {
        let app = config::flavor::Flavor::current().display_name();
        let reason = "Playing audio";

        // 1. xdg-desktop-portal Inhibit (flags: 4 = suspend, 8 = idle/display).
        let portal_flags: u32 = match mode {
            Mode::System => 4,
            Mode::Display => 4 | 8,
            Mode::Off => return None,
        };
        let mut options: HashMap<&'static str, zbus::zvariant::Value<'static>> = HashMap::new();
        options.insert("reason", zbus::zvariant::Value::from(reason));
        // Only a refusal moves on to the next service: a portal that never reports still holds.
        if let Ok((handle, outcome)) = crate::portal::request(
            conn,
            "org.freedesktop.portal.Inhibit",
            "Inhibit",
            options,
            |options| ("", portal_flags, options),
            PORTAL_PATIENCE,
        ) && outcome.is_none_or(|(code, _)| code == 0)
        {
            return Some(Hold::Portal(handle));
        }

        // 2. GNOME / Cinnamon / MATE SessionManager fallback.
        let gnome_flags: u32 = match mode {
            Mode::System => 4,
            Mode::Display => 4 | 8,
            Mode::Off => return None,
        };
        if let Ok(reply) = conn.call_method(
            Some("org.gnome.SessionManager"),
            "/org/gnome/SessionManager",
            Some("org.gnome.SessionManager"),
            "Inhibit",
            &(app, 0u32, reason, gnome_flags),
        ) && let Ok(cookie) = reply.body().deserialize::<u32>()
        {
            return Some(Hold::Gnome(cookie));
        }

        // 3. FreeDesktop ScreenSaver fallback.
        if let Ok(reply) = conn.call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "Inhibit",
            &(app, reason),
        ) && let Ok(cookie) = reply.body().deserialize::<u32>()
        {
            return Some(Hold::ScreenSaver(cookie));
        }
        None
    }

    fn release(conn: &zbus::blocking::Connection, hold: Hold) {
        match hold {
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
