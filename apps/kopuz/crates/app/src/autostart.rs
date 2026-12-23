//! Launch at Login: cross-platform OS autostart registration driven by `system.launch_at_login`.

use gpui_kit::{App, Global};
use store::ConfigModel;

struct Autostart {
    last: Option<bool>,
}

impl Global for Autostart {}

pub fn init(cx: &mut App) {
    cx.set_global(Autostart { last: None });
    let config = ConfigModel::global(cx);
    cx.observe(&config, |_, cx| sync(cx)).detach();
    sync(cx);
}

fn sync(cx: &mut App) {
    let model = ConfigModel::global(cx).read(cx);
    if !model.is_loaded() {
        return;
    }
    let enabled = model.config().system.launch_at_login;
    if !cx.has_global::<Autostart>() {
        return;
    }
    if cx.global::<Autostart>().last == Some(enabled) {
        return;
    }
    // Asking a portal to drop what was never registered could prompt on every start.
    #[cfg(target_os = "linux")]
    if !enabled && cx.global::<Autostart>().last.is_none() && crate::portal::is_sandboxed() {
        cx.global_mut::<Autostart>().last = Some(false);
        return;
    }
    match platform::set_enabled(enabled) {
        Ok(()) => {
            cx.global_mut::<Autostart>().last = Some(enabled);
        }
        Err(error) => {
            tracing::warn!(%error, enabled, "could not update launch-at-login registration");
        }
    }
}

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
         X-GNOME-Autostart-enabled=true\n"
    )
}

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

    fn entry_path() -> anyhow::Result<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or_else(|| anyhow::anyhow!("cannot determine XDG config directory"))?;
        let app_id = config::flavor::Flavor::current().app_id();
        Ok(base.join("autostart").join(format!("{app_id}.desktop")))
    }

    /// A sandbox has an autostart folder of its own, which no login reads, so the portal registers the app.
    fn request_background(enabled: bool) -> anyhow::Result<()> {
        use zbus::zvariant::Value;

        let conn = crate::portal::session()?;
        let options = std::collections::HashMap::from([
            ("reason", Value::from("Launch at login")),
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
        let (code, results) =
            outcome.ok_or_else(|| anyhow::anyhow!("the portal did not answer"))?;
        let granted = results
            .get("autostart")
            .and_then(|value| bool::try_from(value).ok())
            .unwrap_or(false);
        anyhow::ensure!(
            code == 0 && granted == enabled,
            "the desktop declined (response {code})"
        );
        Ok(())
    }

    pub(super) fn set_enabled(enabled: bool) -> anyhow::Result<()> {
        if crate::portal::is_sandboxed() {
            std::thread::Builder::new()
                .name("kopuz-autostart".into())
                .spawn(move || {
                    if let Err(error) = request_background(enabled) {
                        tracing::warn!(%error, enabled, "could not update launch-at-login registration");
                    }
                })?;
            return Ok(());
        }
        let path = entry_path()?;
        if !enabled {
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
            return Ok(());
        }
        let exe = std::env::var_os("APPIMAGE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or(std::env::current_exe()?);
        let flavor = config::flavor::Flavor::current();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = super::desktop_entry(
            flavor.display_name(),
            flavor.app_id(),
            &exe.to_string_lossy(),
        );
        std::fs::write(&path, body)?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::path::PathBuf;

    fn plist_path() -> anyhow::Result<PathBuf> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("cannot determine HOME directory"))?;
        let app_id = config::flavor::Flavor::current().app_id();
        Ok(home
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{app_id}.plist")))
    }

    pub(super) fn set_enabled(enabled: bool) -> anyhow::Result<()> {
        let path = plist_path()?;
        if !enabled {
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
            return Ok(());
        }
        let exe = std::env::current_exe()?;
        let app_id = config::flavor::Flavor::current().app_id();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = super::launch_agent_plist(app_id, &exe.to_string_lossy());
        std::fs::write(&path, body)?;
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegDeleteValueW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn set_enabled(enabled: bool) -> anyhow::Result<()> {
        let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let value_name = wide(config::flavor::Flavor::current().display_name());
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
        let result = if enabled {
            let exe = std::env::current_exe()?;
            let command = format!("\"{}\"", exe.display());
            let data = wide(&command);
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
            if err.is_ok() || err == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                err.ok()
            }
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        result.map_err(Into::into)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod platform {
    pub(super) fn set_enabled(_enabled: bool) -> anyhow::Result<()> {
        Ok(())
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
    fn launch_agent_plist_escapes_xml_and_sets_run_at_load() {
        let content = launch_agent_plist("moe.kopuz.kopuz", "/Applications/Kopuz & Co.app/kopuz");
        assert!(content.contains("<string>moe.kopuz.kopuz</string>"));
        assert!(content.contains("/Applications/Kopuz &amp; Co.app/kopuz"));
        assert!(content.contains("<key>RunAtLoad</key>"));
    }
}
