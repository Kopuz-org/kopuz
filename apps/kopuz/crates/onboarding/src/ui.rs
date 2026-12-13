//! The frames the guide's steps share.

use components::format::t;
use components::settings::Toggle;
use components::{Lockable as _, Segment, Segmented, SettingRow, skin, style};
use config::{SettingKey, SettingsEdit, UiEdit, UiKey, UiStyle};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, ParentElement as _, SharedString, Styled, div, px};
use store::ConfigModel;

pub(crate) fn hint(text: SharedString, cx: &App) -> Div {
    let color = if skin::material() {
        theme::m3(cx).on_surface_variant
    } else {
        style::slate_400(cx)
    };
    div().text_sm().text_color(color).child(text)
}

/// A raised panel holding a few rows, like a settings section.
pub(crate) fn card(cx: &App) -> Div {
    let base = v_flex().w_full().overflow_hidden();
    if skin::material() {
        base.rounded(px(20.)).bg(theme::m3(cx).surface_container)
    } else {
        base.rounded(style::radius_xl())
            .border_1()
            .border_color(style::white(style::BORDER, cx))
            .bg(style::white(style::RAISED, cx))
    }
}

/// Choose between Kopuz's UI styles (including Material 3 Expressive) right inside onboarding.
pub(crate) fn ui_style_row(id: &'static str, cx: &App) -> SettingRow {
    let config = ConfigModel::global(cx).read(cx);
    let current = config.config().ui.ui_style;
    let pinned = config.is_pinned(SettingKey::Ui(UiKey::UiStyle));
    let compact = components::phone::is_compact(cx);
    let styles: Vec<UiStyle> = if compact && current != UiStyle::Vaxry {
        vec![UiStyle::Normal, UiStyle::Material3]
    } else {
        vec![UiStyle::Normal, UiStyle::Vaxry, UiStyle::Material3]
    };
    let selected = styles.iter().position(|style| *style == current);
    let choices = styles.clone();
    let control = Segmented::new(id)
        .fill(true)
        .segments(styles.into_iter().map(|style| {
            let label = match style {
                UiStyle::Normal => t("ui_normal"),
                UiStyle::Vaxry => t("ui_vaxry"),
                UiStyle::Material3 => t("ui_material3"),
            };
            Segment::new(label.clone()).label(label)
        }))
        .selected(selected)
        .lock(pinned)
        .on_select(move |index, _, cx| {
            let Some(&style) = choices.get(*index) else {
                return;
            };
            ConfigModel::edit(cx, SettingsEdit::Ui(UiEdit::UiStyle(style)));
        });
    SettingRow::new(t("ui_style"))
        .stacked()
        .setting(control)
        .bind("ui_style", cx)
        .when(pinned, |row| row.locked(true))
}

/// One switch bound to its config key, with a line saying what turning it on does.
pub(crate) fn toggle(
    key: &'static str,
    title: &'static str,
    description: &'static str,
    on: bool,
    edit: fn(bool) -> SettingsEdit,
    cx: &App,
) -> SettingRow {
    SettingRow::new(t(title))
        .description(t(description))
        .setting(
            Toggle::new(SharedString::from(format!("onboarding-{key}")))
                .enabled(on)
                .on_change(move |on, _, cx| ConfigModel::edit(cx, edit(*on))),
        )
        .bind(key, cx)
}
