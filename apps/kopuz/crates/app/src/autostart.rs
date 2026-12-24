//! Launch at Login: keeps the desktop's login entry in step with `system.launch_at_login`.

use std::sync::mpsc;

use components::format::t;
use config::{SettingsEdit, SystemEdit};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui_kit::{App, Global};
use store::{ConfigModel, Notices};

struct Autostart {
    last: Option<bool>,
    newest: usize,
    requests: mpsc::Sender<Request>,
}

impl Global for Autostart {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Request {
    id: usize,
    enabled: bool,
    /// The person has just moved the toggle, rather than Kopuz checking the entry as it starts.
    by_hand: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Nothing to report; the entry is as asked, or a portal is still waiting on the person.
    Done,
    /// An entry Kopuz did not write is in the way, and stays.
    Foreign,
    /// The desktop or the person said no.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Refused,
}

type Answer = (Request, anyhow::Result<Outcome>);

pub fn init(cx: &mut App) {
    let (requests, mut answers) = start_worker(platform::set_enabled);
    cx.set_global(Autostart {
        last: None,
        newest: 0,
        requests,
    });
    cx.spawn(async move |cx| {
        while let Some((request, outcome)) = answers.next().await {
            cx.update(|cx| settle(request, outcome, cx));
        }
    })
    .detach();
    let config = ConfigModel::global(cx);
    cx.observe(&config, |_, cx| sync(cx)).detach();
    sync(cx);
}

/// One thread for every request, since a portal prompt can outlast the next choice and must not land after it.
fn start_worker(
    apply: impl Fn(bool) -> anyhow::Result<Outcome> + Send + 'static,
) -> (mpsc::Sender<Request>, UnboundedReceiver<Answer>) {
    let (requests, queue) = mpsc::channel::<Request>();
    let (answered, answers) = unbounded();
    let worker = std::thread::Builder::new()
        .name("kopuz-autostart".into())
        .spawn(move || {
            while let Ok(first) = queue.recv() {
                let request = queue.try_iter().last().unwrap_or(first);
                let _ = answered.unbounded_send((request, apply(request.enabled)));
            }
        });
    if let Err(error) = worker {
        tracing::warn!(%error, "could not start the launch-at-login thread");
    }
    (requests, answers)
}

fn sync(cx: &mut App) {
    let model = ConfigModel::global(cx).read(cx);
    if !model.is_loaded() {
        return;
    }
    let enabled = model.config().system.launch_at_login;
    let autostart = cx.global_mut::<Autostart>();
    let last = autostart.last.replace(enabled);
    if last == Some(enabled) {
        return;
    }
    // Asking a portal to drop what was never registered could prompt on every start.
    #[cfg(target_os = "linux")]
    if !enabled && last.is_none() && crate::portal::is_sandboxed() && registered().is_none() {
        return;
    }
    autostart.newest += 1;
    let request = Request {
        id: autostart.newest,
        enabled,
        by_hand: last.is_some(),
    };
    let _ = autostart.requests.send(request);
}

/// Say what kept a choice from taking effect, and put the toggle back when it did not.
fn settle(request: Request, outcome: anyhow::Result<Outcome>, cx: &mut App) {
    let enabled = request.enabled;
    let failed = match outcome {
        Ok(Outcome::Done) => false,
        Ok(Outcome::Foreign) => {
            if request.by_hand {
                Notices::info(t("launch_at_login_foreign"), cx);
            }
            false
        }
        Ok(Outcome::Refused) => true,
        Err(error) => {
            tracing::warn!(%error, enabled, "could not update launch-at-login registration");
            // At login the desktop may still be starting; the next launch tries again.
            request.by_hand
        }
    };
    if !failed || cx.global::<Autostart>().newest != request.id {
        return;
    }
    Notices::error(t("launch_at_login_failed"), cx);
    // A pinned setting would come straight back and ask again.
    if enabled
        && !ConfigModel::global(cx)
            .read(cx)
            .is_locked("launch_at_login")
    {
        cx.global_mut::<Autostart>().last = Some(false);
        ConfigModel::edit(cx, SettingsEdit::System(SystemEdit::LaunchAtLogin(false)));
    }
}

/// What entries go by; a debug build keeps its own, so it never drops the installed app's.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn entry_id() -> String {
    let app_id = config::flavor::Flavor::current().app_id();
    if cfg!(debug_assertions) {
        format!("{app_id}.debug")
    } else {
        app_id.to_string()
    }
}

/// Remembers a registration that cannot carry a mark of its own: the portal's and the Run key's.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn record_path() -> anyhow::Result<std::path::PathBuf> {
    let dirs = config::flavor::project_dirs()
        .ok_or_else(|| anyhow::anyhow!("cannot determine the data directory"))?;
    Ok(dirs.data_local_dir().join(if cfg!(debug_assertions) {
        "autostart-debug"
    } else {
        "autostart"
    }))
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn registered() -> Option<String> {
    std::fs::read_to_string(record_path().ok()?).ok()
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn record(registration: Option<&str>) -> anyhow::Result<()> {
    let path = record_path()?;
    match registration {
        Some(text) => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, text)?;
        }
        None => remove_if_present(&path)?,
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows", test))]
fn remove_if_present(path: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Write the entry at `path`, or remove it without a `body`; one that lacks Kopuz's `marker` is the user's own and stays.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn update_entry(
    path: &std::path::Path,
    marker: &str,
    body: Option<&str>,
) -> anyhow::Result<Outcome> {
    let foreign = match std::fs::read(path) {
        Ok(entry) => !String::from_utf8_lossy(&entry).contains(marker),
        // A dangling link or an unreadable file is still somebody's.
        Err(_) => path.symlink_metadata().is_ok(),
    };
    if foreign {
        tracing::info!(path = %path.display(), "leaving an autostart entry Kopuz did not write alone");
        return Ok(Outcome::Foreign);
    }
    let Some(body) = body else {
        remove_if_present(path)?;
        return Ok(Outcome::Done);
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, body)?;
    Ok(Outcome::Done)
}

/// Nix starts `.kopuz-wrapped` through a `kopuz` script, both under a store path the next upgrade leaves behind.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn login_path(
    mut exe: std::path::PathBuf,
    search: Option<&std::ffi::OsStr>,
    store: &std::path::Path,
) -> std::path::PathBuf {
    let wrapper = exe
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix('.')?.strip_suffix("-wrapped"))
        .map(|name| exe.with_file_name(name))
        .filter(|wrapper| wrapper.is_file());
    if let Some(wrapper) = wrapper {
        exe = wrapper;
    }
    if !exe.starts_with(store) {
        return exe;
    }
    // Any installed version will do: after an upgrade the profile no longer leads to this one.
    let installed = exe.file_name().zip(search).and_then(|(name, search)| {
        std::env::split_paths(search)
            .filter(|dir| dir.is_absolute() && !dir.starts_with(store))
            .map(|dir| dir.join(name))
            .find(|path| std::fs::canonicalize(path).is_ok_and(|real| real.starts_with(store)))
    });
    installed.unwrap_or(exe)
}

#[cfg(any(target_os = "linux", test))]
const DESKTOP_ENTRY_MARKER: &str = "X-Kopuz-Autostart=true";

#[cfg(any(target_os = "linux", test))]
fn desktop_entry(app_name: &str, app_id: &str, exe: &str) -> String {
    let sanitized: String = exe
        .chars()
        .filter(|&c| c != '\n' && c != '\r' && c != '\0')
        .collect();
    let escaped = sanitized
        .replace('\\', "\\\\\\\\")
        .replace('"', "\\\\\"")
        .replace('$', "\\\\$")
        .replace('`', "\\\\`")
        .replace('%', "%%");
    let quoted = format!("\"{escaped}\"");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name={app_name}\n\
         Exec={quoted}\n\
         Icon={app_id}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n\
         {DESKTOP_ENTRY_MARKER}\n"
    )
}

#[cfg(any(target_os = "macos", test))]
const LAUNCH_AGENT_MARKER: &str = "<!-- Written by Kopuz -->";

#[cfg(any(target_os = "macos", test))]
fn launch_agent_plist(app_id: &str, exe: &str) -> String {
    let escape_xml = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         {LAUNCH_AGENT_MARKER}\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
           <key>Label</key>\n\
           <string>{}</string>\n\
           <key>ProgramArguments</key>\n\
           <array>\n\
             <string>{}</string>\n\
           </array>\n\
           <key>RunAtLoad</key>\n\
           <true/>\n\
         </dict>\n\
         </plist>\n",
        escape_xml(app_id),
        escape_xml(exe),
    )
}

#[cfg(target_os = "linux")]
mod platform {
    use std::path::PathBuf;

    use super::Outcome;

    fn entry_path() -> anyhow::Result<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or_else(|| anyhow::anyhow!("cannot determine XDG config directory"))?;
        Ok(base
            .join("autostart")
            .join(format!("{}.desktop", super::entry_id())))
    }

    /// A sandbox has an autostart folder of its own, which no login reads, so the portal registers the app.
    fn request_background(enabled: bool) -> anyhow::Result<Outcome> {
        use zbus::zvariant::Value;

        let conn = crate::portal::session()?;
        let options = std::collections::HashMap::from([
            ("reason", Value::from(i18n::t("launch_at_login"))),
            ("autostart", Value::from(enabled)),
        ]);
        // The desktop may put the question to the user.
        let (_, outcome) = crate::portal::request(
            &conn,
            "org.freedesktop.portal.Background",
            "RequestBackground",
            options,
            |options| ("", options),
            std::time::Duration::from_secs(120),
        )?;
        let Some((code, results)) = outcome else {
            tracing::warn!("the portal has not said whether Kopuz may start at login");
            return Ok(Outcome::Done);
        };
        let granted = results
            .get("autostart")
            .and_then(|value| bool::try_from(value).ok());
        if let Some(granted) = granted {
            super::record(granted.then_some("portal"))?;
        }
        if code == 0 && granted.unwrap_or(false) == enabled {
            return Ok(Outcome::Done);
        }
        tracing::warn!(
            code,
            enabled,
            "the desktop declined to change launch at login"
        );
        Ok(Outcome::Refused)
    }

    pub(super) fn set_enabled(enabled: bool) -> anyhow::Result<Outcome> {
        if crate::portal::is_sandboxed() {
            return request_background(enabled);
        }
        let body = enabled.then(launch_entry).transpose()?;
        super::update_entry(&entry_path()?, super::DESKTOP_ENTRY_MARKER, body.as_deref())
    }

    fn launch_entry() -> anyhow::Result<String> {
        let exe = match std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
            Some(image) => PathBuf::from(image),
            None => super::login_path(
                std::env::current_exe()?,
                std::env::var_os("PATH").as_deref(),
                std::path::Path::new("/nix/store"),
            ),
        };
        let flavor = config::flavor::Flavor::current();
        Ok(super::desktop_entry(
            flavor.display_name(),
            flavor.app_id(),
            &exe.to_string_lossy(),
        ))
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::path::PathBuf;

    use super::Outcome;

    fn plist_path() -> anyhow::Result<PathBuf> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("cannot determine HOME directory"))?;
        Ok(home
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{}.plist", super::entry_id())))
    }

    pub(super) fn set_enabled(enabled: bool) -> anyhow::Result<Outcome> {
        let body = if enabled {
            let exe = std::env::current_exe()?;
            Some(super::launch_agent_plist(
                &super::entry_id(),
                &exe.to_string_lossy(),
            ))
        } else {
            None
        };
        super::update_entry(&plist_path()?, super::LAUNCH_AGENT_MARKER, body.as_deref())
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::Outcome;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_ANY,
        RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    enum RunValue {
        Missing,
        Command(String),
        Unreadable,
    }

    fn read_value(subkey: &[u16], name: &[u16]) -> RunValue {
        let (subkey, name) = (PCWSTR(subkey.as_ptr()), PCWSTR(name.as_ptr()));
        let mut text = vec![0u16; 1024];
        let mut bytes = (text.len() * 2) as u32;
        // SAFETY: both strings are null-terminated, and `bytes` is the buffer's size.
        let (present, read) = unsafe {
            (
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    subkey,
                    name,
                    RRF_RT_ANY,
                    None,
                    None,
                    None,
                ),
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    subkey,
                    name,
                    RRF_RT_REG_SZ,
                    None,
                    Some(text.as_mut_ptr().cast()),
                    Some(&mut bytes),
                ),
            )
        };
        if present == ERROR_FILE_NOT_FOUND {
            return RunValue::Missing;
        }
        if read.is_err() {
            return RunValue::Unreadable;
        }
        let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        RunValue::Command(String::from_utf16_lossy(&text[..end]))
    }

    pub(super) fn set_enabled(enabled: bool) -> anyhow::Result<Outcome> {
        let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = config::flavor::Flavor::current().display_name();
        // A debug build keeps its own value, so it never drops the installed app's.
        let value_name = if cfg!(debug_assertions) {
            wide(&format!("{name} (debug)"))
        } else {
            wide(name)
        };
        let ours = match read_value(&subkey, &value_name) {
            RunValue::Missing => true,
            RunValue::Command(command) => super::registered() == Some(command),
            RunValue::Unreadable => false,
        };
        if !ours {
            tracing::info!("leaving a Run value Kopuz did not write alone");
            return Ok(Outcome::Foreign);
        }
        let command = if enabled {
            Some(format!("\"{}\"", std::env::current_exe()?.display()))
        } else {
            None
        };
        if let Some(command) = &command {
            super::record(Some(command))?;
        }
        let mut hkey = HKEY::default();
        // SAFETY: Registry key handle is closed before returning.
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
            .ok()?;
        }
        let result = if let Some(command) = &command {
            let data = wide(command);
            let bytes =
                unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 2) };
            unsafe {
                RegSetValueExW(
                    hkey,
                    PCWSTR(value_name.as_ptr()),
                    Some(0),
                    REG_SZ,
                    Some(bytes),
                )
            }
            .ok()
        } else {
            let err = unsafe { RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr())) };
            if err.is_ok() || err == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                err.ok()
            }
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        result?;
        if !enabled {
            super::record(None)?;
        }
        Ok(Outcome::Done)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod platform {
    use super::Outcome;

    pub(super) fn set_enabled(_enabled: bool) -> anyhow::Result<Outcome> {
        Ok(Outcome::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_contains_expected_xdg_fields() {
        let content = desktop_entry("Kopuz", "moe.kopuz.kopuz", "/usr/bin/kopuz");
        assert!(content.contains("Type=Application"));
        assert!(content.contains("Name=Kopuz"));
        assert!(content.contains("Exec=\"/usr/bin/kopuz\""));
        assert!(content.contains("Icon=moe.kopuz.kopuz"));
        assert!(content.contains("X-GNOME-Autostart-enabled=true"));
    }

    #[test]
    fn a_path_with_special_characters_survives_the_exec_line() {
        let entry = desktop_entry(
            "Kopuz",
            "moe.kopuz.kopuz",
            r#"/opt/a "b" $c `d` %e\f/kopuz"#,
        );
        let exec = r#"Exec="/opt/a \\"b\\" \\$c \\`d\\` %%e\\\\f/kopuz""#;
        assert!(entry.contains(exec), "{entry}");
    }

    #[test]
    fn a_choice_made_during_a_portal_prompt_is_the_last_to_land() {
        let (prompt, answer) = mpsc::channel::<()>();
        let (requests, answers) = start_worker(move |_| {
            answer.recv()?;
            Ok(Outcome::Done)
        });
        for (id, enabled) in [(1, true), (2, false), (3, true), (4, false)] {
            let request = Request {
                id,
                enabled,
                by_hand: true,
            };
            requests.send(request).unwrap();
        }
        drop(requests);
        for _ in 0..4 {
            let _ = prompt.send(());
        }
        let landed: Vec<_> = futures::executor::block_on(answers.collect());
        assert_eq!(landed.last().unwrap().0.id, 4);
        assert!(landed.windows(2).all(|pair| pair[0].0.id < pair[1].0.id));
    }

    #[test]
    fn launch_agent_plist_escapes_xml_and_sets_run_at_load() {
        let content = launch_agent_plist("moe.kopuz.kopuz", "/Applications/Kopuz & Co.app/kopuz");
        assert!(content.contains("<string>moe.kopuz.kopuz</string>"));
        assert!(content.contains("/Applications/Kopuz &amp; Co.app/kopuz"));
        assert!(content.contains("<key>RunAtLoad</key>"));
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kopuz-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::canonicalize(dir).unwrap()
    }

    #[test]
    fn only_an_entry_kopuz_wrote_is_replaced_or_removed() {
        let dir = scratch("autostart-entry");
        let path = dir.join("autostart/kopuz.desktop");
        let update = |body: Option<&String>| {
            update_entry(&path, DESKTOP_ENTRY_MARKER, body.map(String::as_str)).unwrap()
        };
        let [old, new] =
            ["/old/kopuz", "/new/kopuz"].map(|exe| desktop_entry("Kopuz", "moe.kopuz.kopuz", exe));

        update(None);
        update(Some(&old));
        assert_eq!(update(Some(&new)), Outcome::Done);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), new);
        update(None);
        assert!(!path.exists());

        let own = "[Desktop Entry]\nExec=/opt/mine/kopuz --offline\n";
        std::fs::write(&path, own).unwrap();
        assert_eq!(update(None), Outcome::Foreign);
        assert_eq!(update(Some(&new)), Outcome::Foreign);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), own);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_is_left_alone() {
        let dir = scratch("autostart-link");
        let path = dir.join("kopuz.desktop");
        let target = dir.join("gone");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        update_entry(&path, DESKTOP_ENTRY_MARKER, Some("new")).unwrap();
        update_entry(&path, DESKTOP_ENTRY_MARKER, None).unwrap();
        assert!(path.symlink_metadata().is_ok() && !target.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_launch_agent_carries_its_marker() {
        assert!(launch_agent_plist("moe.kopuz.kopuz", "/kopuz").contains(LAUNCH_AGENT_MARKER));
    }

    #[cfg(unix)]
    #[test]
    fn login_starts_the_nix_wrapper_through_the_profile() {
        let dir = scratch("autostart-nix");
        let store = dir.join("store");
        for version in ["1", "2"] {
            let bin = store.join(version).join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("kopuz"), "").unwrap();
            std::fs::write(bin.join(".kopuz-wrapped"), "").unwrap();
        }
        let profile = dir.join("profile/bin");
        std::fs::create_dir_all(&profile).unwrap();
        std::os::unix::fs::symlink(store.join("2/bin/kopuz"), profile.join("kopuz")).unwrap();

        let old = store.join("1/bin/.kopuz-wrapped");
        let search =
            std::env::join_paths([store.join("1/bin"), dir.join("none"), profile.clone()]).unwrap();
        assert_eq!(
            login_path(old.clone(), Some(&search), &store),
            profile.join("kopuz")
        );
        assert_eq!(login_path(old, None, &store), store.join("1/bin/kopuz"));
        let plain = std::path::PathBuf::from("/usr/bin/kopuz");
        assert_eq!(login_path(plain.clone(), Some(&search), &store), plain);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
