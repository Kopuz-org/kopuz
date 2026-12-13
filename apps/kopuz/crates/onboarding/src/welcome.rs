//! The welcome: what Kopuz is, the language to see it in, and a word for desktop-app users.

use components::format::t;
use components::{Choice, SettingRow};
use config::{SettingsEdit, UiEdit};
use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement as _, SharedString, Styled};
use store::ConfigModel;

use crate::FirstRun;

impl FirstRun {
    pub(crate) fn welcome_step(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let current = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .language
            .clone();
        let mut options: Vec<_> = i18n::available_languages()
            .iter()
            .map(|(code, name)| (code.to_string(), SharedString::from(*name)))
            .collect();
        options.insert(0, ("auto".to_string(), t("language_auto")));
        let language = Choice::new("onboarding-language", current, options).on_change(
            ConfigModel::writer(|value| SettingsEdit::Ui(UiEdit::Language(value))),
        );
        let mut column = v_flex().w_full().gap_4().child(
            crate::ui::card(cx)
                .child(
                    SettingRow::new(t("language"))
                        .setting(language)
                        .bind("language", cx),
                )
                .child(crate::ui::ui_style_row("onboarding-ui-style", cx)),
        );
        if !cfg!(target_os = "android") {
            column = column.child(crate::ui::hint(t("onboarding_desktop_library_note"), cx));
        }
        column.into_any_element()
    }
}
