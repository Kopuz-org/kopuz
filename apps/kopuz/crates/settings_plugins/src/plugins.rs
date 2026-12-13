//! Marketplace: community plugins and community themes.

use api::{PluginCatalog, PluginInfo, PluginOrigin, Table};
use components::format::{t, t_with};
use components::{
    Badge, BadgeTone, EmptyState, Heading, Loading, SectionHeading, Segment, Segmented,
};
use components::{icons, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Task, Window, div, px, rems,
};
use link::Link;
use store::{Invalidation, Navigator, Notices, Route, TablesChanged};

use crate::themes::CommunityThemes;
use crate::ui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarketSection {
    Plugins,
    Themes,
}

pub struct Plugins {
    section: MarketSection,
    themes: Entity<CommunityThemes>,
    catalog: Option<PluginCatalog>,
    /// Why the last read of the catalog failed, while there is no catalog to show.
    failed: Option<SharedString>,
    /// The plugin an install or removal is running for; one at a time.
    busy: Option<String>,
    /// Whether the panel is too narrow for a row's actions to sit beside its text.
    narrow: bool,
    _fetch: Option<Task<()>>,
    _subscription: Subscription,
}

impl Plugins {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Plugins swapped in from the plugin directory arrive as a change to the plugins table.
        let subscription = cx.subscribe(
            &Invalidation::global(cx),
            |this, _, event: &TablesChanged, cx| {
                if event.touches(&[Table::Plugins, Table::Servers]) {
                    this.refetch(cx);
                }
            },
        );
        let themes = cx.new(|cx| CommunityThemes::new(window, cx));
        let mut this = Self {
            section: MarketSection::Plugins,
            themes,
            catalog: None,
            failed: None,
            busy: None,
            narrow: false,
            _fetch: None,
            _subscription: subscription,
        };
        this.refetch(cx);
        this
    }

    fn refetch(&mut self, cx: &mut Context<Self>) {
        let call = Link::global(cx).call(|api| async move { api.plugins().await });
        self._fetch = Some(cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(catalog) => {
                        this.catalog = Some(catalog);
                        this.failed = None;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "reading the plugins failed");
                        this.failed = Some(store::human(&error));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `network` is the hosts and grants shown beside the button; the daemon refuses a listing that changed since.
    fn install(&mut self, id: String, network: Vec<String>, cx: &mut Context<Self>) {
        self.busy = Some(id.clone());
        cx.notify();
        let call = Link::global(cx).call({
            let id = id.clone();
            move |api| async move { api.install_plugin(id, network).await }
        });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                if let Err(error) = result {
                    tracing::warn!(%error, %id, "installing a plugin failed");
                    Notices::failed(&error, cx);
                }
                this.busy = None;
                this.refetch(cx);
            })
            .ok();
        })
        .detach();
    }

    fn uninstall(&mut self, id: String, cx: &mut Context<Self>) {
        self.busy = Some(id.clone());
        cx.notify();
        let call = Link::global(cx).call({
            let id = id.clone();
            move |api| async move { api.uninstall_plugin(id).await }
        });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                if let Err(error) = result {
                    tracing::warn!(%error, %id, "removing a plugin failed");
                    Notices::failed(&error, cx);
                }
                this.busy = None;
                this.refetch(cx);
            })
            .ok();
        })
        .detach();
    }

    fn row(&self, plugin: &PluginInfo, cx: &mut Context<Self>) -> AnyElement {
        let community = plugin.origin == PluginOrigin::Community;
        let working = self.busy.as_deref() == Some(plugin.id.as_str());
        let idle = self.busy.is_none();
        let version = plugin
            .installed_version
            .clone()
            .or_else(|| plugin.available_version.clone())
            .unwrap_or_default();
        let origin = if community {
            t("plugin_community")
        } else {
            t("plugin_official")
        };
        let reaches = (!plugin.network.is_empty()).then(|| {
            t_with(
                "plugin_reaches",
                &[("hosts", hosts(&plugin.network).into())],
            )
        });
        let update_reaches = plugin
            .update
            .as_ref()
            .map(api::PluginUpdate::new_hosts)
            .filter(|added| !added.is_empty())
            .map(|added| t_with("plugin_update_reaches", &[("hosts", hosts(&added).into())]));
        // What an update newly asks for is warned of before it is installed, like a new host.
        let adds = |grant| {
            plugin
                .update
                .as_ref()
                .is_some_and(|update| update.adds(grant))
        };
        let reads_library = plugin.reads_library || adds(api::LIBRARY_GRANT);
        let controls_playback = plugin.controls_playback || adds(api::PLAYBACK_GRANT);
        let reads_audio = plugin.reads_audio || adds(api::AUDIO_GRANT);
        let keeps_storage = plugin.keeps_storage || adds(api::STORAGE_GRANT);
        let reads_folders = plugin.reads_folders || adds(api::FOLDERS_GRANT);
        let byline = (!plugin.author.is_empty())
            .then(|| t_with("plugin_by", &[("author", plugin.author.clone().into())]));

        let mut actions = h_flex()
            .flex_wrap()
            .gap_2()
            .when(!self.narrow, |row| row.flex_shrink_0())
            .when(self.narrow, |row| row.justify_end());
        let id = plugin.id.clone();
        // An update waiting for its hosts can replace an official plugin too; only removal is community-only.
        if plugin.update.is_some() {
            let id = id.clone();
            let network = plugin.consent();
            actions =
                actions.child(
                    self.button(
                        format!("plugin-update-{id}"),
                        t("plugin_update"),
                        working,
                        idle,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.install(id.clone(), network.clone(), cx)
                    })),
                );
        } else if community && plugin.installed_version.is_none() {
            let id = id.clone();
            let network = plugin.consent();
            actions =
                actions.child(
                    self.button(
                        format!("plugin-install-{id}"),
                        t("plugin_install"),
                        working,
                        idle,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.install(id.clone(), network.clone(), cx)
                    })),
                );
        }
        // Its fields live under Connectivity, which this is the way to.
        if plugin.integration && plugin.installed_version.is_some() {
            actions = actions.child(
                self.button(
                    format!("plugin-set-up-{id}"),
                    t("plugin_set_up"),
                    false,
                    true,
                    cx,
                )
                .on_click(|_, _, cx| {
                    Navigator::navigate(
                        Route::Settings {
                            section: Some("connectivity".into()),
                        },
                        cx,
                    );
                    // The route may already say Connectivity, with Plugins picked from the rail since.
                    store::ask_settings_section("connectivity", cx);
                }),
            );
        }
        // A package manager's plugin is its own to remove.
        if community && !plugin.system && on_disk(plugin) {
            let name = SharedString::from(plugin.name.clone());
            let remove = Button::new(SharedString::from(format!("plugin-remove-{id}")))
                .custom(style::tint_text_button(cx.theme().danger, cx))
                .small()
                .label(t("plugin_remove"))
                .disabled(!idle)
                .on_click(cx.listener(move |_, _, window, cx| {
                    let this = cx.entity();
                    let id = id.clone();
                    components::dialogs::confirm(
                        components::dialogs::ConfirmKind::Delete,
                        name.clone(),
                        t_with("plugin_remove_body", &[("name", name.to_string().into())]),
                        move |_, cx| {
                            let id = id.clone();
                            this.update(cx, |this, cx| this.uninstall(id, cx));
                        },
                        window,
                        cx,
                    );
                }));
            actions = actions.child(components::phone::touch_height(remove, cx));
        }

        h_flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap_5()
            .when(self.narrow, |row| row.flex_col().items_stretch())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(ui::label(SharedString::from(plugin.name.clone())))
                            .child(Badge::new(origin).tone(BadgeTone::Neutral))
                            .when(plugin.system, |line| {
                                line.child(Badge::new(t("plugin_system")).tone(BadgeTone::Neutral))
                            })
                            .when(!plugin.sandboxed, |line| {
                                line.child(Badge::new(t("plugin_native")).tone(BadgeTone::Neutral))
                            })
                            .when(plugin.integration, |line| {
                                line.child(
                                    Badge::new(t("plugin_integration")).tone(BadgeTone::Neutral),
                                )
                            })
                            .child(ui::hint(version.into(), cx)),
                    )
                    .children(byline.map(|byline| ui::hint(byline, cx)))
                    .when(!plugin.description.is_empty(), |text| {
                        text.child(ui::hint(plugin.description.clone().into(), cx))
                    })
                    .children(reaches.map(|reaches| ui::hint(reaches, cx)))
                    .when(plugin.integration, |text| {
                        text.child(ui::hint(t("plugin_integration_hint"), cx))
                    })
                    .when(reads_library, |text| {
                        text.child(
                            h_flex()
                                .gap_1()
                                .text_xs()
                                .text_color(cx.theme().warning)
                                .child(icons::icon(icons::WARNING).size_3())
                                .child(t("plugin_reads_library")),
                        )
                    })
                    .when(reads_audio, |text| {
                        text.child(
                            h_flex()
                                .gap_1()
                                .text_xs()
                                .text_color(cx.theme().warning)
                                .child(icons::icon(icons::WARNING).size_3())
                                .child(t("plugin_reads_audio")),
                        )
                    })
                    .when(keeps_storage, |text| {
                        text.child(
                            h_flex()
                                .gap_1()
                                .text_xs()
                                .text_color(cx.theme().warning)
                                .child(icons::icon(icons::WARNING).size_3())
                                .child(t("plugin_keeps_storage")),
                        )
                    })
                    .when(controls_playback, |text| {
                        text.child(
                            h_flex()
                                .gap_1()
                                .text_xs()
                                .text_color(cx.theme().warning)
                                .child(icons::icon(icons::WARNING).size_3())
                                .child(t("plugin_controls_playback")),
                        )
                    })
                    .when(reads_folders, |text| {
                        text.child(
                            h_flex()
                                .gap_1()
                                .text_xs()
                                .text_color(cx.theme().warning)
                                .child(icons::icon(icons::WARNING).size_3())
                                .child(t("plugin_reads_folders")),
                        )
                    })
                    .children(update_reaches.map(|warning| {
                        h_flex()
                            .gap_1()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(icons::icon(icons::WARNING).size_3())
                            .child(warning)
                    })),
            )
            .when(working, |row| {
                row.child(ui::hint(t("plugin_working"), cx).flex_shrink_0())
            })
            .when(!working, |row| row.child(actions))
            .into_any_element()
    }

    fn button(
        &self,
        id: String,
        label: SharedString,
        working: bool,
        idle: bool,
        cx: &App,
    ) -> Button {
        let button = Button::new(SharedString::from(id))
            .custom(style::soft_button(cx.theme().foreground, cx))
            .small()
            .label(label)
            .loading(working)
            .disabled(!idle);
        components::phone::touch_height(button, cx)
    }
}

/// An update is only ever a build of a plugin already on disk, even one an update waiting across a restart left unloaded.
fn on_disk(plugin: &PluginInfo) -> bool {
    plugin.installed_version.is_some() || plugin.update.is_some()
}

/// The hosts as the user reads them; `$server` is the address the source was added with.
fn hosts(network: &[String]) -> String {
    network
        .iter()
        .map(|host| match host.as_str() {
            "$server" => t("plugin_your_server").to_string(),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl Render for Plugins {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let switcher = Segmented::new("marketplace-section")
            .segments([
                Segment::new("plugins").label(t("plugins")),
                Segment::new("themes").label(t("marketplace_themes")),
            ])
            .selected(Some(match self.section {
                MarketSection::Plugins => 0,
                MarketSection::Themes => 1,
            }))
            .on_select(cx.listener(|this, index: &usize, _, cx| {
                let next = match index {
                    1 => MarketSection::Themes,
                    _ => MarketSection::Plugins,
                };
                if this.section != next {
                    this.section = next;
                    if next == MarketSection::Themes {
                        this.themes.update(cx, |themes, cx| themes.refetch(cx));
                    }
                    cx.notify();
                }
            }));

        if self.section == MarketSection::Themes {
            return ui::section(t("marketplace"))
                .opaque()
                .child(switcher)
                .child(self.themes.clone());
        }

        let room = components::measure::width(("plugins-width", cx.entity_id()), window, cx);
        self.narrow = components::phone::is_compact(cx)
            || room.below_or(
                style::to_px(rems(28.), window),
                window.viewport_size().width < px(900.),
                cx,
            );
        let catalog = self.catalog.clone().unwrap_or_default();
        let unreachable = catalog.marketplace_error.clone().map(|error| {
            t_with(
                "plugins_marketplace_unreachable",
                &[("error", error.into())],
            )
        });
        let (installed, available): (Vec<_>, Vec<_>) =
            catalog.plugins.iter().partition(|plugin| on_disk(plugin));

        let bundled_only = option_env!("KOPUZ_FDROID") == Some("1");
        let mut card = ui::card(cx)
            .relative()
            .child(room.probe())
            .when(!bundled_only, |card| {
                card.child(ui::hint(t("plugins_description"), cx))
            });
        if let Some(reason) = self.failed.clone().filter(|_| self.catalog.is_none()) {
            let retry = cx.listener(|this, _, _, cx| this.refetch(cx));
            return ui::section(t("marketplace"))
                .opaque()
                .child(switcher)
                .child(
                    card.child(
                        EmptyState::failed(t("settings_read_failed"), retry)
                            .detail(reason)
                            .compact(),
                    ),
                );
        }
        if self.catalog.is_none() {
            return ui::section(t("marketplace"))
                .opaque()
                .child(switcher)
                .child(card.child(Loading::new().compact()));
        }
        card = card.child(SectionHeading::new(t("plugins_installed")).heading(Heading::Group));
        for plugin in &installed {
            card = card.child(self.row(plugin, cx));
        }
        if bundled_only {
            return ui::section(t("marketplace"))
                .opaque()
                .child(switcher)
                .child(card);
        }
        card = card.child(SectionHeading::new(t("plugins_marketplace")).heading(Heading::Group));
        card = match unreachable {
            Some(unreachable) => card.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().warning)
                    .child(unreachable),
            ),
            None if available.is_empty() && self.catalog.is_some() => {
                card.child(EmptyState::new(t("plugins_marketplace_empty")).compact())
            }
            None => card,
        };
        for plugin in &available {
            card = card.child(self.row(plugin, cx));
        }
        ui::section(t("marketplace"))
            .opaque()
            .child(switcher)
            .child(card)
    }
}
