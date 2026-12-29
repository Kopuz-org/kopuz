//! The log folder on this machine: open it, bundle it into one file for a bug report, and a debug crash.

use std::path::PathBuf;

use components::format::{t, t_with};
use components::phone::touch_height;
use components::settings::SettingRow;
use components::{icons, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::{AnyElement, App, IntoElement};
use store::Notices;

const EXPORT_NAME: &str = "kopuz-logs.txt";

/// Each action as its own settings row, so a search finds it.
pub(crate) fn rows(cx: &App) -> Vec<AnyElement> {
    let open = touch_height(
        Button::new("open-logs-folder")
            .custom(style::soft_button(cx.theme().foreground, cx))
            .small()
            .icon(icons::icon(icons::FOLDER))
            .label(t("open_logs_folder"))
            .on_click(|_, _, cx| open_folder(cx)),
        cx,
    );
    let export_button = touch_height(
        Button::new("export-logs")
            .custom(style::soft_button(cx.theme().foreground, cx))
            .small()
            .icon(icons::icon(icons::DOWNLOAD))
            .label(t("export_logs"))
            .on_click(|_, _, cx| export(cx)),
        cx,
    );
    let mut rows = vec![
        SettingRow::new(t("open_logs_folder")).control(open),
        SettingRow::new(t("export_logs")).control(export_button),
    ];
    if cfg!(debug_assertions) {
        // TODO(i18n): a debug-build tool, English-only in the Dioxus app too.
        rows.push(
            SettingRow::new("Trigger crash (debug)").control(touch_height(
                Button::new("trigger-crash")
                    .custom(style::soft_button(cx.theme().danger, cx))
                    .small()
                    .icon(icons::icon(icons::WARNING))
                    .label("Trigger crash (debug)")
                    .on_click(|_, _, _| panic!("manual crash trigger from settings (debug build)")),
                cx,
            )),
        );
    }
    rows.into_iter()
        .filter_map(|row| row.shown(cx))
        .map(IntoElement::into_any_element)
        .collect()
}

fn open_folder(cx: &mut App) {
    if let Err(error) = utils::logs::open_log_dir() {
        tracing::warn!(%error, "could not open the logs folder");
        Notices::error(
            t_with("logs_open_failed", &[("error", error.to_string().into())]),
            cx,
        );
    }
}

/// Where the save dialog starts; the log folder itself is a cache nobody browses to.
pub(crate) fn export_dir() -> PathBuf {
    directories::UserDirs::new()
        .map(|dirs| dirs.download_dir().unwrap_or(dirs.home_dir()).to_path_buf())
        .unwrap_or_default()
}

/// Android has no save dialog, so the export does nothing there.
fn export(cx: &mut App) {
    if cfg!(target_os = "android") {
        return;
    }
    let prompt = cx.prompt_for_new_path(&export_dir(), Some(EXPORT_NAME));
    cx.spawn(async move |cx| {
        let Some(dest) = store::picked(prompt, cx).await else {
            return;
        };
        let written = cx
            .background_executor()
            .spawn(async move {
                utils::logs::export_logs_named(
                    &dest,
                    &[utils::logs::APP_LATEST, utils::logs::DAEMON_LATEST],
                )
            })
            .await;
        match written {
            Ok(_) => cx.update(|cx| Notices::info(t("logs_exported"), cx)),
            Err(error) => {
                tracing::warn!(%error, "could not export the logs");
                cx.update(|cx| {
                    Notices::error(
                        t_with("logs_export_failed", &[("error", error.to_string().into())]),
                        cx,
                    )
                });
            }
        }
    })
    .detach();
}
