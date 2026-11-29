//! Settings: the category rail and the panel it shows; each category lives in its own crate.

use components::format::{t, t_with};
use components::marker::Along;
use components::{Bar, Callout, EmptyState, PageHeader, SearchField, Tab, TabStrip, icons, style};
use config::{SettingsLayout, UiStyle};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Subscription, Window, div, px, rems,
};
use settings_appearance::AppearanceSettings;
use settings_interface::InterfaceSettings;
use settings_playback::PlaybackSettings;
use settings_plugins::Plugins;
use settings_sources::SourceSettings;
use store::ConfigModel;

/// `border-white/9` under the fan, over `bg-black/92`.
const FAN_BORDER: f32 = 0.09;
const FAN_BG: f32 = 0.92;
/// `text-white/70` on the line under an empty panel.
const NOTICE: f32 = 0.70;
/// A phone's categories, three to a line: all nine show at once without a strip to scroll sideways.
const PHONE_COLUMNS: u16 = 3;
/// A phone category's height: its glyph over its label, more than a touch target.
const PHONE_CATEGORY: f32 = 56.;
/// `text-white/70`, a category not chosen.
const PHONE_IDLE: f32 = 0.70;

/// Which panel the rail is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    General,
    Appearance,
    Interface,
    Library,
    Connectivity,
    Plugins,
    Offline,
    Metadata,
    Player,
    Tools,
}

impl Category {
    pub const ALL: &'static [Category] = &[
        Category::General,
        Category::Appearance,
        Category::Interface,
        Category::Library,
        Category::Connectivity,
        Category::Plugins,
        Category::Offline,
        Category::Metadata,
        Category::Player,
        Category::Tools,
    ];

    /// The `Route::Settings { section }` name, which is also how an anchor asks for a category.
    pub fn slug(self) -> &'static str {
        match self {
            Category::General => "general",
            Category::Appearance => "appearance",
            Category::Interface => "interface",
            Category::Library => "library",
            Category::Connectivity => "connectivity",
            Category::Plugins => "plugins",
            Category::Offline => "offline",
            Category::Metadata => "metadata",
            Category::Player => "player",
            Category::Tools => "tools",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|category| category.slug() == slug)
    }

    fn label(self) -> SharedString {
        t(match self {
            Category::General => "settings_general",
            Category::Appearance => "settings_customization",
            Category::Interface => "settings_interface",
            Category::Library => "settings_library",
            Category::Connectivity => "settings_connectivity",
            Category::Plugins => "plugins",
            Category::Offline => "settings_offline",
            Category::Metadata => "settings_metadata",
            Category::Player => "settings_player",
            Category::Tools => "settings_tools",
        })
    }

    fn icon(self) -> &'static str {
        match self {
            Category::General => icons::SETTINGS,
            Category::Appearance => icons::GRID,
            Category::Interface => icons::ROWS,
            Category::Library => icons::LIBRARY,
            Category::Connectivity => icons::SPEAKER,
            Category::Plugins => icons::GEARS,
            Category::Offline => icons::DOWNLOAD,
            Category::Metadata => icons::EDIT,
            Category::Player => icons::PLAY,
            Category::Tools => icons::WARNING,
        }
    }
}

pub struct Settings {
    category: Category,
    scroll: gpui_kit::ScrollHandle,
    search: Entity<InputState>,
    searching: bool,
    appearance: Entity<AppearanceSettings>,
    interface: Entity<InterfaceSettings>,
    sources: Entity<SourceSettings>,
    plugins: Entity<Plugins>,
    playback: Entity<PlaybackSettings>,
    _subscriptions: Vec<Subscription>,
}

impl Settings {
    pub fn new(section: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let category = section
            .and_then(|section| Category::from_slug(&section))
            .unwrap_or(Category::General);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("settings_search")));
        // The box is new, so whatever a previous visit was filtering by is not.
        components::settings::set_query("", cx);
        let subscriptions = vec![
            cx.subscribe(&search, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let typed = state.read(cx).value().to_string();
                    this.filter(&typed, cx);
                }
            }),
            cx.observe(&ConfigModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe_global::<store::SettingsSection>(|this, cx| {
                let slug = cx.global::<store::SettingsSection>().slug.clone();
                if let Some(category) = Category::from_slug(&slug)
                    && category != this.category
                {
                    this.select(category, cx);
                    cx.notify();
                }
            }),
        ];
        let mut settings = Self {
            category,
            scroll: gpui_kit::ScrollHandle::new(),
            search,
            searching: false,
            appearance: cx.new(|cx| AppearanceSettings::new(window, cx)),
            interface: cx.new(|cx| InterfaceSettings::new(window, cx)),
            sources: cx.new(|cx| SourceSettings::new(window, cx)),
            plugins: cx.new(|cx| Plugins::new(window, cx)),
            playback: cx.new(|cx| PlaybackSettings::new(window, cx)),
            _subscriptions: subscriptions,
        };
        settings.select(category, cx);
        settings
    }

    /// Filtering spans every category, so the panels stop showing one section each while it lasts.
    fn filter(&mut self, typed: &str, cx: &mut Context<Self>) {
        components::settings::set_query(typed, cx);
        let searching = components::settings::query(cx).is_some();
        if searching == self.searching {
            cx.notify();
            return;
        }
        self.searching = searching;
        if searching {
            self.appearance.update(cx, |panel, cx| panel.show(None, cx));
            self.sources.update(cx, |panel, cx| panel.show(None, cx));
            self.playback.update(cx, |panel, cx| panel.show(None, cx));
            cx.notify();
        } else {
            self.select(self.category, cx);
        }
    }

    /// Show one category, telling its crate which of its sections to draw.
    fn select(&mut self, category: Category, cx: &mut Context<Self>) {
        self.category = category;
        let section = Some(SharedString::from(category.slug()));
        match category {
            Category::General | Category::Appearance => self
                .appearance
                .update(cx, |panel, cx| panel.show(section, cx)),
            // Neither panel has sections to pick.
            Category::Interface | Category::Plugins => {}
            Category::Library | Category::Connectivity => {
                self.sources.update(cx, |panel, cx| panel.show(section, cx))
            }
            _ => self
                .playback
                .update(cx, |panel, cx| panel.show(section, cx)),
        }
        cx.notify();
    }

    /// A category rail entry was clicked; a search that was on is what it replaces.
    fn choose(&mut self, category: Category, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching {
            self.search
                .update(cx, |state, cx| state.set_value("", window, cx));
            self.searching = false;
            components::settings::set_query("", cx);
        }
        self.select(category, cx);
    }

    fn panel(&self) -> AnyElement {
        if self.searching {
            return v_flex()
                .w_full()
                .gap_4()
                .child(self.appearance.clone())
                .child(self.interface.clone())
                .child(self.sources.clone())
                .child(self.plugins.clone())
                .child(self.playback.clone())
                .into_any_element();
        }
        match self.category {
            Category::Appearance | Category::General => self.appearance.clone().into_any_element(),
            Category::Interface => self.interface.clone().into_any_element(),
            Category::Library | Category::Connectivity => self.sources.clone().into_any_element(),
            Category::Plugins => self.plugins.clone().into_any_element(),
            Category::Offline | Category::Metadata | Category::Player | Category::Tools => {
                self.playback.clone().into_any_element()
            }
        }
    }
}

impl Settings {
    fn fan(&self, along: Along, bar: Bar, cx: &mut Context<Self>) -> TabStrip {
        let tabs = Category::ALL.iter().map(|category| {
            Tab::new(category.slug(), category.icon()).label(Some(category.label()))
        });
        TabStrip::new("settings-fan", along, bar)
            .roving("SettingsRail")
            .current(Some(self.category.slug()))
            .tabs(tabs)
            .on_select(cx.listener(|this, index: &usize, window, cx| {
                if let Some(category) = Category::ALL.get(*index).copied() {
                    this.choose(category, window, cx);
                }
            }))
    }

    /// The category fan, as its top-bar branch. A mostly sideways scroll stops at the strip, or the page
    /// would read it as a vertical one.
    fn rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let strip = self.fan(Along::Row, Bar::Rule, cx);
        h_flex()
            .id("settings-fan-scroll")
            .w_full()
            .flex_none()
            .mb_4()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .on_scroll_wheel(|event, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                if delta.x.abs() > delta.y.abs() {
                    cx.stop_propagation();
                }
            })
            .border_b_1()
            .border_color(style::white(FAN_BORDER, cx))
            .bg(components::settings::panel_background(FAN_BG, cx))
            .child(strip)
    }

    /// A phone's fan: the categories in even rows of three, each its glyph over its label.
    fn phone_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.category;
        div()
            .w_full()
            .flex_none()
            .mb_4()
            .grid()
            .grid_cols(PHONE_COLUMNS)
            .gap_1()
            .children(Category::ALL.iter().copied().map(|category| {
                let active = category == current;
                v_flex()
                    .id(SharedString::from(format!(
                        "settings-fan-{}",
                        category.slug()
                    )))
                    .min_w_0()
                    .min_h(px(PHONE_CATEGORY))
                    .px_1()
                    .py_1()
                    .gap_1()
                    .items_center()
                    .justify_center()
                    .rounded(style::radius_lg())
                    .bg(match active {
                        true => style::accent(style::PICKED, cx),
                        false => style::white(style::RAISED, cx),
                    })
                    .text_color(match active {
                        true => cx.theme().primary,
                        false => style::white(PHONE_IDLE, cx),
                    })
                    .text_size(components::phone::BODY)
                    .font_weight(match active {
                        true => FontWeight::SEMIBOLD,
                        false => FontWeight::MEDIUM,
                    })
                    .cursor_pointer()
                    .child(icons::icon(category.icon()).size(px(18.)).flex_shrink_0())
                    .child(
                        div()
                            .max_w_full()
                            .min_w_0()
                            .truncate()
                            .child(category.label()),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.choose(category, window, cx)),
                    )
            }))
    }

    /// The CD branch: the fan held beside the panel, centred on the window; the disc is rotated clip-paths GPUI cannot draw.
    fn disc(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("settings-fan-disc")
            .flex_none()
            .w(rems(15.))
            .h_full()
            .px_3()
            .justify_center()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(style::white(FAN_BORDER, cx))
            .bg(components::settings::panel_background(FAN_BG, cx))
            .child(self.fan(Along::Column, Bar::Pill, cx))
    }

    /// The box that filters every category at once.
    fn search_box(&self) -> impl IntoElement {
        div()
            .w_full()
            .mb_4()
            .child(SearchField::new(&self.search).cleanable(true))
    }

    /// Nothing to edit until the daemon has answered; dead controls would save nothing.
    fn unavailable(&self, cx: &App) -> impl IntoElement {
        v_flex()
            .w_full()
            .py_8()
            .child(
                EmptyState::new(t("settings_unavailable"))
                    .icon(icons::WARNING)
                    .action(t("retry_now"), |_, _, cx| {
                        ConfigModel::global(cx).update(cx, |config, cx| config.reload(cx));
                    }),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_xs()
                    .text_color(style::white(NOTICE, cx))
                    .child(t("settings_unavailable_hint")),
            )
    }

    /// One notice per kind of layer that pins a setting, above the fan.
    fn managed_notice(&self, locks: &[api::SettingLock]) -> impl IntoElement {
        v_flex().w_full().mb_4().gap_2().children(
            lock_notices(locks)
                .into_iter()
                .map(|notice| Callout::new(t(notice)).icon(icons::LOCK)),
        )
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        components::scroll::smooth("settings-panel", &self.scroll, window, cx);
        let config = ConfigModel::global(cx);
        let loaded = config.read(cx).is_loaded();
        let locks = config.read(cx).locks().to_vec();
        let compact = ::theme::mobile::is_compact(cx);
        let disc = loaded && !compact && {
            let ui = &config.read(cx).config().ui;
            ui.settings_layout == SettingsLayout::Cd && ui.ui_style != UiStyle::Material3
        };
        let empty = self.searching && components::settings::nothing_matched(cx);
        // The sections note their rows as they draw, after this judgement; if they noted new ones,
        // judge again next frame so a search that matched nothing says so without another keystroke.
        if self.searching {
            cx.on_next_frame(window, |_, _, cx| {
                if components::settings::is_misjudged(cx) {
                    cx.notify();
                }
            });
        }
        let typed = SharedString::from(self.search.read(cx).value().to_string());
        // The scroller sits at the root, or beside the disc: a nested `flex_1 min_h_0` child of a column measured no height here.
        let page = v_flex()
            .id("settings-panel")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                v_flex()
                    .w_full()
                    .max_w(rems(80.))
                    .mx_auto()
                    .px_6()
                    .py_7()
                    .when(compact, |column| column.px_4().py_4())
                    .child(PageHeader::new(t("settings")))
                    .map(|page| {
                        if !loaded {
                            return page.child(self.unavailable(cx));
                        }
                        page.child(self.search_box())
                            .when(!locks.is_empty(), |page| {
                                page.child(self.managed_notice(&locks))
                            })
                            .when(!disc && !compact, |page| page.child(self.rail(cx)))
                            .when(compact, |page| page.child(self.phone_rail(cx)))
                            .when(empty, |page| {
                                page.child(EmptyState::new(t_with(
                                    "no_results_found",
                                    &[("query", typed.to_string().into())],
                                )))
                            })
                            .child(self.panel())
                    }),
            );
        if !disc {
            return page.size_full().into_any_element();
        }
        h_flex()
            .size_full()
            .child(self.disc(cx))
            .child(page.flex_1().min_w_0().h_full())
            .into_any_element()
    }
}

/// The notice keys for each kind of layer that pins a setting, so the banner names only what does.
fn lock_notices(locks: &[api::SettingLock]) -> Vec<&'static str> {
    let pinned_by = |kind: fn(&api::LockSource) -> bool| locks.iter().any(|lock| kind(&lock.by));
    [
        (
            pinned_by(|by| matches!(by, api::LockSource::Managed(_))),
            "settings_managed_notice",
        ),
        (
            pinned_by(|by| matches!(by, api::LockSource::DropIn(_))),
            "settings_dropin_notice",
        ),
        (
            pinned_by(|by| matches!(by, api::LockSource::Env(_))),
            "settings_env_notice",
        ),
    ]
    .into_iter()
    .filter_map(|(pinned, notice)| pinned.then_some(notice))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::lock_notices;

    fn lock(by: api::LockSource) -> api::SettingLock {
        api::SettingLock {
            key: config::SettingKey::Ui(config::UiKey::Theme),
            by,
        }
    }

    #[test]
    fn the_banner_names_only_the_layers_that_pin() {
        let dropin = lock(api::LockSource::DropIn("/x/settings.d/30-c.toml".into()));
        let env = lock(api::LockSource::Env("KOPUZ_CONFIG_THEME".into()));
        assert!(lock_notices(&[]).is_empty());
        assert_eq!(
            lock_notices(std::slice::from_ref(&dropin)),
            vec!["settings_dropin_notice"]
        );
        assert_eq!(
            lock_notices(&[env.clone(), dropin, env]),
            vec!["settings_dropin_notice", "settings_env_notice"]
        );
    }
}
