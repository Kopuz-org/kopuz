//! Community themes in the Marketplace: preview, install, apply, or remove shared themes.

use std::collections::HashMap;

use api::{CommunityTheme, ThemeCatalog};
use components::format::{t, t_with};
use components::{Badge, BadgeTone, EmptyState, Loading, ThemePreview, icons, style};
use config::{CustomTheme, CustomThemeOp, SettingsEdit, UiEdit};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, Task, Window, div, px,
};
use link::Link;
use store::{ConfigModel, Navigator, Notices, Route};

use crate::ui;

/// Prefix for themes installed from the community marketplace so they never collide with hand-crafted ones.
fn local_id(theme: &CommunityTheme) -> String {
    format!("community-{}", theme.id)
}

pub struct CommunityThemes {
    catalog: Option<ThemeCatalog>,
    failed: Option<SharedString>,
    _fetch: Option<Task<()>>,
    _config: Subscription,
}

impl CommunityThemes {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = cx.observe(&ConfigModel::global(cx), |_, _, cx| cx.notify());
        let mut this = Self {
            catalog: None,
            failed: None,
            _fetch: None,
            _config: config,
        };
        this.refetch(cx);
        this
    }

    pub fn refetch(&mut self, cx: &mut Context<Self>) {
        let call = Link::global(cx).call(|api| async move { api.community_themes().await });
        self._fetch = Some(cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(catalog) => {
                        this.catalog = Some(catalog);
                        this.failed = None;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "reading community themes failed");
                        this.failed = Some(store::human(&error));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn install_and_apply(&self, theme: &CommunityTheme, apply: bool, cx: &mut Context<Self>) {
        let id = local_id(theme);
        let vars: HashMap<String, String> = theme
            .vars
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        ConfigModel::edit(
            cx,
            SettingsEdit::Ui(UiEdit::CustomThemes(CustomThemeOp::Put {
                name: id.clone(),
                theme: CustomTheme {
                    name: theme.name.clone(),
                    vars,
                },
            })),
        );
        if apply {
            ConfigModel::edit(cx, SettingsEdit::Ui(UiEdit::Theme(id)));
        }
        Notices::info(SharedString::from(theme.name.clone()), cx);
    }

    fn apply_existing(&self, id: String, cx: &mut Context<Self>) {
        ConfigModel::edit(cx, SettingsEdit::Ui(UiEdit::Theme(id)));
    }

    fn remove(&self, id: String, cx: &mut Context<Self>) {
        let in_use = ConfigModel::global(cx).read(cx).config().ui.theme == id;
        ConfigModel::edit(
            cx,
            SettingsEdit::Ui(UiEdit::CustomThemes(CustomThemeOp::Delete { name: id })),
        );
        if in_use {
            ConfigModel::edit(cx, SettingsEdit::Ui(UiEdit::Theme("default".to_string())));
        }
    }

    fn theme_card(&self, theme: &CommunityTheme, cx: &mut Context<Self>) -> AnyElement {
        let id = local_id(theme);
        let cfg = ConfigModel::global(cx).read(cx);
        let installed = cfg.config().ui.custom_themes.contains_key(&id);
        let active = cfg.config().ui.theme == id;
        let vars: HashMap<String, String> = theme
            .vars
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let byline = (!theme.author.is_empty())
            .then(|| t_with("plugin_by", &[("author", theme.author.clone().into())]));

        let mut actions = h_flex().flex_wrap().gap_2().items_center();
        if active {
            actions =
                actions.child(Badge::new(t("marketplace_theme_active")).tone(BadgeTone::Accent));
        } else if installed {
            let apply_id = id.clone();
            actions = actions.child(components::phone::touch_height(
                Button::new(SharedString::from(format!("theme-apply-{}", theme.id)))
                    .primary()
                    .small()
                    .label(t("marketplace_theme_apply"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_existing(apply_id.clone(), cx);
                    })),
                cx,
            ));
        } else {
            let install_theme = theme.clone();
            actions = actions.child(components::phone::touch_height(
                Button::new(SharedString::from(format!("theme-install-{}", theme.id)))
                    .primary()
                    .small()
                    .label(t("plugin_install"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.install_and_apply(&install_theme, true, cx);
                    })),
                cx,
            ));
        }

        if installed {
            let remove_id = id.clone();
            actions = actions.child(components::phone::touch_height(
                Button::new(SharedString::from(format!("theme-remove-{}", theme.id)))
                    .custom(style::tint_text_button(cx.theme().danger, cx))
                    .small()
                    .label(t("plugin_remove"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove(remove_id.clone(), cx);
                    })),
                cx,
            ));
        }

        v_flex()
            .w_full()
            .gap_3()
            .p_4()
            .rounded(style::radius_lg())
            .border_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .bg(style::white(style::RAISED, cx))
            .child(ThemePreview::new(vars))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(160.))
                            .gap_0p5()
                            .child(ui::label(SharedString::from(theme.name.clone())))
                            .children(byline.map(|line| ui::hint(line, cx)))
                            .when(!theme.description.is_empty(), |col| {
                                col.child(ui::hint(
                                    SharedString::from(theme.description.clone()),
                                    cx,
                                ))
                            }),
                    )
                    .child(actions),
            )
            .into_any_element()
    }
}

impl Render for CommunityThemes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(ui::hint(t("marketplace_themes_description"), cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(components::phone::touch_height(
                        Button::new("themes-open-editor")
                            .custom(style::soft_button(cx.theme().foreground, cx))
                            .small()
                            .icon(icons::icon(icons::PLUS))
                            .label(t("marketplace_theme_open_editor"))
                            .on_click(|_, _, cx| {
                                Navigator::navigate(
                                    Route::Settings {
                                        section: Some("appearance".into()),
                                    },
                                    cx,
                                );
                                store::ask_settings_section("appearance", cx);
                            }),
                        cx,
                    ))
                    .child(components::phone::touch_height(
                        Button::new("themes-refresh")
                            .custom(style::soft_button(cx.theme().foreground, cx))
                            .small()
                            .icon(icons::icon(icons::REFRESH))
                            .label(t("refresh"))
                            .on_click(cx.listener(|this, _, _, cx| this.refetch(cx))),
                        cx,
                    )),
            );

        let mut card = ui::card(cx).child(header);
        if let Some(reason) = self.failed.clone().filter(|_| self.catalog.is_none()) {
            let retry = cx.listener(|this, _, _, cx| this.refetch(cx));
            return card.child(
                EmptyState::failed(t("settings_read_failed"), retry)
                    .detail(reason)
                    .compact(),
            );
        }
        let Some(catalog) = self.catalog.clone() else {
            return card.child(Loading::new().compact());
        };
        if let Some(error) = catalog.marketplace_error {
            card = card.child(div().text_sm().text_color(cx.theme().warning).child(t_with(
                "marketplace_themes_unreachable",
                &[("error", error.into())],
            )));
        }
        if catalog.themes.is_empty() {
            return card.child(EmptyState::new(t("marketplace_themes_empty")).compact());
        }
        for theme in &catalog.themes {
            card = card.child(self.theme_card(theme, cx));
        }
        card
    }
}
