//! Connectivity: everything configured per account rather than per source, as the daemon lists it.

use std::collections::{HashMap, HashSet};

use api::schema::FieldValue;
use api::{BrowserProfile, ConnectKind, IntegrationInfo, IntegrationPanel, Table};
use components::format::{t, t_with, text};
use components::settings::Choice;
use components::{
    Disclosure, FieldChanged, IntegrationPanelView, Loading, PanelFilter, SchemaForm, act_on_panel,
    icons, style,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled, Subscription, Task, WeakEntity, Window, div,
};
use link::Link;
use store::{ConfigModel, Notice, Notices, Query};

use crate::ui;

/// Plugin integrations are the ones that can show a panel.
const PLUGIN_PREFIX: &str = "plugin:";
const PANEL_POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// Answer one integration's fields; a refusal puts the form back. The value is never logged.
fn write_settings(
    id: String,
    value: FieldValue,
    query: Entity<Query<Vec<IntegrationInfo>>>,
    form: WeakEntity<SchemaForm>,
    window: &mut Window,
    cx: &mut App,
) {
    let key = value.key.clone();
    let call = Link::global(cx)
        .call(move |api| async move { api.set_integration_settings(id, vec![value]).await });
    window
        .spawn(cx, async move |cx| match call.await {
            Ok(_) => {
                cx.update(|_, cx| query.update(cx, |query, cx| query.refresh(cx)))
                    .ok();
            }
            Err(error) => {
                form.update_in(cx, |form, window, cx| {
                    form.revert(&key, window, cx);
                    Notices::failed(&error, cx);
                })
                .ok();
            }
        })
        .detach();
}

struct IntegrationForm {
    form: Entity<SchemaForm>,
    _subscription: Subscription,
}

pub struct Integrations {
    query: Entity<Query<Vec<IntegrationInfo>>>,
    forms: HashMap<String, IntegrationForm>,
    /// Read only once an integration connects from a browser, since it walks the host's profiles.
    profiles: Option<(Entity<Query<Vec<BrowserProfile>>>, Subscription)>,
    /// The profile picked per integration, before Connect is pressed.
    picked: HashMap<String, String>,
    connecting: HashSet<String>,
    /// The i18n key of the section title.
    heading: &'static str,
    collapsed: bool,
    /// The integrations whose folded form is open.
    opened: HashSet<String>,
    panels: Entity<Query<Vec<IntegrationPanel>>>,
    views: HashMap<String, Entity<IntegrationPanelView>>,
    /// Runs while the page draws; each tick asks for a draw, so one that brings none means the page is hidden.
    poll: Option<Task<()>>,
    drawn: bool,
    _subscriptions: Vec<Subscription>,
}

impl Integrations {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = ConfigModel::global(cx);
        let query = cx.new(|cx| {
            Query::new(
                &[Table::Servers],
                |api| async move { api.integrations().await },
                cx,
            )
        });
        let panels =
            cx.new(|cx| Query::new(&[], |api| async move { api.integration_panels().await }, cx));
        let subscriptions = vec![
            cx.observe_in(&panels, window, |this, _, window, cx| {
                this.sync_panels(window, cx)
            }),
            cx.observe_in(&query, window, |this, _, window, cx| {
                this.sync_forms(window, cx)
            }),
            cx.observe_in(&config, window, |this, _, window, cx| {
                this.sync_forms(window, cx)
            }),
        ];
        // The listing may already be cached, in which case no observer would ever fire.
        cx.defer_in(window, |this, window, cx| this.sync_forms(window, cx));
        Self {
            query,
            forms: HashMap::new(),
            profiles: None,
            picked: HashMap::new(),
            connecting: HashSet::new(),
            heading: "connectivity",
            collapsed: false,
            opened: HashSet::new(),
            panels,
            views: HashMap::new(),
            poll: None,
            drawn: false,
            _subscriptions: subscriptions,
        }
    }

    fn listed(&self, cx: &App) -> Vec<IntegrationInfo> {
        self.query.read(cx).value().cloned().unwrap_or_default()
    }

    /// One form per integration, rebuilt only when the daemon's fields change under it.
    fn sync_forms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locked = ConfigModel::global(cx).read(cx).locked_names();
        let listed = self.listed(cx);
        let from_browser = listed
            .iter()
            .any(|integration| integration.connect == ConnectKind::BrowserProfile);
        if from_browser && self.profiles.is_none() {
            let profiles =
                cx.new(|cx| Query::new(&[], |api| async move { api.browser_profiles().await }, cx));
            let subscription = cx.observe(&profiles, |_, _, cx| cx.notify());
            self.profiles = Some((profiles, subscription));
        }
        self.forms
            .retain(|id, _| listed.iter().any(|integration| &integration.id == id));
        for integration in listed {
            let specs = integration.fields.clone();
            let held = self.forms.entry(integration.id.clone()).or_insert_with(|| {
                let form = cx.new(|cx| SchemaForm::new(specs.clone(), window, cx));
                let id = integration.id.clone();
                let query = self.query.clone();
                let subscription = cx.subscribe_in(
                    &form,
                    window,
                    move |_, form, event: &FieldChanged, window, cx| {
                        write_settings(
                            id.clone(),
                            event.0.clone(),
                            query.clone(),
                            form.downgrade(),
                            window,
                            cx,
                        );
                    },
                );
                IntegrationForm {
                    form,
                    _subscription: subscription,
                }
            });
            let (locked, configured) = (locked.clone(), integration.configured);
            held.form.update(cx, |form, cx| {
                form.sync(specs, locked, configured, window, cx)
            });
        }
        cx.notify();
    }

    /// One view per plugin that has a panel, redrawn only when its sections change.
    fn sync_panels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panels = self.panels.read(cx).value().cloned().unwrap_or_default();
        let before = self.views.len();
        self.views
            .retain(|id, _| panels.iter().any(|panel| &panel.id == id));
        let mut added = false;
        for panel in panels {
            let view = self.views.entry(panel.id.clone()).or_insert_with(|| {
                added = true;
                let (id, query) = (panel.id.clone(), self.panels.clone());
                cx.new(|_| {
                    IntegrationPanelView::new(
                        panel.id.clone(),
                        move |section, control, value, text, cx| {
                            let act = (section.into(), control.into(), value, text.into());
                            act_on_panel(id.clone(), act, query.clone(), cx);
                        },
                    )
                })
            });
            view.update(cx, |view, cx| {
                view.set_sections(&panel.sections, PanelFilter::All, window, cx)
            });
        }
        if added || before != self.views.len() {
            cx.notify();
        }
    }

    fn has_plugin(&self, cx: &App) -> bool {
        self.listed(cx)
            .iter()
            .any(|integration| integration.configured && integration.id.starts_with(PLUGIN_PREFIX))
    }

    /// Read the panels every tick while the page is drawn, and stop once it is not.
    fn ensure_polling(&mut self, cx: &mut Context<Self>) {
        self.drawn = true;
        if self.poll.is_some() || !self.has_plugin(cx) {
            return;
        }
        let panels = self.panels.clone();
        panels.update(cx, |panels, cx| panels.refresh(cx));
        self.poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PANEL_POLL).await;
                let go = this.update(cx, |this, cx| {
                    if !std::mem::take(&mut this.drawn) {
                        this.poll = None;
                        return false;
                    }
                    this.read_panels(cx);
                    // An unchanged panel notifies nothing, yet a shown page must draw to prove it.
                    cx.notify();
                    true
                });
                if !go.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    /// A read still in flight is left to land; starting another would cancel it.
    fn read_panels(&self, cx: &mut Context<Self>) {
        if self.panels.read(cx).is_loading() {
            return;
        }
        self.panels.update(cx, |panels, cx| panels.refresh(cx));
    }

    fn disconnect(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.connecting.insert(id.clone()) {
            return;
        }
        cx.notify();
        let query = self.query.clone();
        let call = Link::global(cx).call({
            let id = id.clone();
            move |api| async move { api.clear_integration(id).await }
        });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.connecting.remove(&id);
                match result {
                    Ok(()) => query.update(cx, |query, cx| query.refresh(cx)),
                    Err(error) => Notices::failed(&error, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn connect(&mut self, id: String, name: SharedString, cx: &mut Context<Self>) {
        if !self.connecting.insert(id.clone()) {
            return;
        }
        cx.notify();
        let call = Link::global(cx).call({
            let id = id.clone();
            move |api| async move { api.authenticate_integration(id).await }
        });
        let query = self.query.clone();
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.connecting.remove(&id);
                match result {
                    Ok(_) => {
                        query.update(cx, |query, cx| query.refresh(cx));
                        Notices::info(
                            t_with(
                                "integration_connected",
                                &[("name", name.to_string().into())],
                            ),
                            cx,
                        );
                    }
                    Err(error) => {
                        let reason = t_with(
                            "signin_failed",
                            &[("error", store::human(&error).to_string().into())],
                        );
                        Notices::push(Notice::failure(&error, reason), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The section's title key, for a host that shows this under another heading.
    pub fn set_heading(&mut self, key: &'static str) {
        self.heading = key;
    }

    /// Fold each integration's form behind its name until it is opened.
    pub fn set_collapsed(&mut self, on: bool) {
        self.collapsed = on;
    }

    fn connect_from_browser(&mut self, id: String, profile: String, cx: &mut Context<Self>) {
        self.connecting.insert(id.clone());
        cx.notify();
        let query = self.query.clone();
        let call = Link::global(cx).call({
            let id = id.clone();
            move |api| async move { api.connect_integration_from_browser(id, profile).await }
        });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.connecting.remove(&id);
                match result {
                    Ok(_) => query.update(cx, |query, cx| query.refresh(cx)),
                    Err(error) => {
                        tracing::warn!(%error, %id, "connecting an integration from a browser failed");
                        Notices::failed(&error, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Connect from a browser profile already signed in to the service, beside the fields that take a pasted credential.
    fn browser_row(
        &self,
        id: &str,
        name: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let profiles = self
            .profiles
            .as_ref()
            .and_then(|(query, _)| query.read(cx).value().cloned())
            .unwrap_or_default();
        let selected = profiles
            .iter()
            .find(|profile| self.picked.get(id) == Some(&profile.id))
            .or(profiles.first())
            .map(|profile| profile.id.clone())
            .unwrap_or_default();
        let busy = self.connecting.contains(id);
        let controls = if profiles.is_empty() {
            ui::hint(t("integration_browser_none"), cx).into_any_element()
        } else {
            let options = profiles
                .iter()
                .map(|profile| {
                    let label = t_with(
                        "integration_browser_profile",
                        &[
                            ("name", profile.name.clone().into()),
                            ("browser", profile.browser.clone().into()),
                        ],
                    );
                    (profile.id.clone(), label)
                })
                .collect();
            let this = cx.entity().downgrade();
            let compact = components::phone::is_compact(cx);
            h_flex()
                .gap_2()
                .items_center()
                .when(compact, |controls| {
                    controls.w_full().flex_col().items_stretch()
                })
                .child(
                    Choice::new(
                        SharedString::from(format!("browser-profile-{id}")),
                        selected.clone(),
                        options,
                    )
                    .on_change({
                        let id = id.to_string();
                        move |profile: String, cx| {
                            this.update(cx, |this, cx| {
                                this.picked.insert(id.clone(), profile);
                                cx.notify();
                            })
                            .ok();
                        }
                    }),
                )
                .child({
                    let connect = Button::new(SharedString::from(format!("connect-browser-{id}")))
                        .custom(style::soft_button(cx.theme().foreground, cx))
                        .small()
                        .label(match busy {
                            true => t("integration_connecting"),
                            false => {
                                t_with("integration_connect", &[("name", name.to_string().into())])
                            }
                        })
                        .disabled(busy)
                        .on_click(cx.listener({
                            let id = id.to_string();
                            move |this: &mut Self, _, _, cx| {
                                this.connect_from_browser(id.clone(), selected.clone(), cx)
                            }
                        }));
                    components::phone::touch_height(connect, cx)
                })
                .into_any_element()
        };
        h_flex()
            .w_full()
            .flex_wrap()
            .gap_3()
            .justify_between()
            .items_center()
            .child(div().text_sm().child(t("integration_browser_title")))
            .child(controls)
    }

    fn integration(
        &self,
        integration: &IntegrationInfo,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let id = integration.id.clone();
        let name = text(&integration.name);
        let configured = integration.configured;
        let success = cx.theme().success;
        let busy = self.connecting.contains(&id);
        let collapsed = self.collapsed;
        let opened = self.opened.contains(&id);
        let body = v_flex()
            .w_full()
            .gap_2()
            .children(self.forms.get(&id).map(|held| held.form.clone()))
            .children(
                self.views
                    .get(&id)
                    .filter(|_| configured && id.starts_with(PLUGIN_PREFIX))
                    .cloned(),
            )
            .when(integration.connect == ConnectKind::WebSignIn, |row| {
                let connect = {
                    let (id, name) = (id.clone(), name.clone());
                    cx.listener(move |this: &mut Self, _, _, cx| {
                        this.connect(id.clone(), name.clone(), cx)
                    })
                };
                if configured {
                    row.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(icons::icon(icons::CHECK).text_color(success))
                            .child(div().text_sm().child(t_with(
                                "integration_connected",
                                &[("name", name.to_string().into())],
                            )))
                            .child(components::phone::touch_height(
                                Button::new(SharedString::from(format!("reconnect-{id}")))
                                    .ghost()
                                    .small()
                                    .label(match busy {
                                        true => t("integration_connecting"),
                                        false => t("reconnect"),
                                    })
                                    .disabled(busy)
                                    .on_click(connect),
                                cx,
                            )),
                    )
                } else {
                    row.child(
                        h_flex().child(components::phone::touch_height(
                            Button::new(SharedString::from(format!("connect-{id}")))
                                .small()
                                .custom(style::soft_button(cx.theme().foreground, cx))
                                .label(match busy {
                                    true => t("integration_connecting"),
                                    false => t_with(
                                        "integration_connect",
                                        &[("name", name.to_string().into())],
                                    ),
                                })
                                .disabled(busy)
                                .on_click(connect),
                            cx,
                        )),
                    )
                }
            })
            .when(integration.connect == ConnectKind::BrowserProfile, |row| {
                row.child(self.browser_row(&id, &name, cx))
            })
            .when(configured, |row| {
                let id = id.clone();
                row.child(
                    h_flex().child(components::phone::touch_height(
                        Button::new(SharedString::from(format!("disconnect-{id}")))
                            .custom(style::tint_text_button(cx.theme().danger, cx))
                            .small()
                            .label(t("sign_out"))
                            .disabled(busy)
                            .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                this.disconnect(id.clone(), cx)
                            })),
                        cx,
                    )),
                )
            });
        if !collapsed {
            return v_flex()
                .w_full()
                .gap_2()
                .child(ui::label(name))
                .child(body)
                .into_any_element();
        }
        Disclosure::new(SharedString::from(format!("integration-{id}")), name)
            .open(opened)
            .on_toggle(cx.listener(move |this: &mut Self, _, _, cx| {
                if !this.opened.remove(&id) {
                    this.opened.insert(id.clone());
                }
                cx.notify();
            }))
            .child(body)
            .into_any_element()
    }
}

impl Render for Integrations {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_polling(cx);
        let listed = self.listed(cx);
        let failure = self
            .query
            .read(cx)
            .error()
            .filter(|_| listed.is_empty())
            .map(store::human)
            .map(|reason| {
                let retry = cx.listener(|this, _, _, cx| {
                    this.query.update(cx, |query, cx| query.refresh(cx));
                });
                components::EmptyState::failed(t("settings_read_failed"), retry)
                    .detail(reason)
                    .compact()
            });
        let unsettled = !self.query.read(cx).is_settled();
        ui::section(t(self.heading)).opaque().child(
            ui::card(cx)
                .children(failure)
                .when(unsettled, |card| card.child(Loading::new().compact()))
                .children(
                    listed
                        .iter()
                        .map(|integration| self.integration(integration, cx)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    fn plugin() -> IntegrationInfo {
        IntegrationInfo {
            id: format!("{PLUGIN_PREFIX}mixer"),
            configured: true,
            ..IntegrationInfo::default()
        }
    }

    #[gpui_kit::test]
    fn polling_goes_on_while_the_panels_do_not_change(cx: &mut TestAppContext) {
        // The link talks to its tokio runtime from another thread, which the test scheduler refuses by default.
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            i18n::init("en");
            link::init(
                link::Address::Socket("/nonexistent/kopuz.sock".into()),
                false,
                cx,
            )
            .expect("a link that has not connected yet");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
        let (page, cx) = cx.add_window_view(Integrations::new);
        // Held queries answer without a call, so a tick brings nothing to notify about.
        page.update(cx, |page, cx| {
            page.query = cx.new(|cx| Query::held(&[], vec![plugin()], cx));
            page.panels = cx.new(|cx| Query::held(&[], Vec::new(), cx));
            cx.notify();
        });
        cx.run_until_parked();

        for _ in 0..5 {
            cx.executor().advance_clock(PANEL_POLL * 2);
            cx.run_until_parked();
        }

        assert!(page.read_with(cx, |page, _| page.poll.is_some()));
    }

    #[gpui_kit::test]
    fn a_slow_panel_read_is_not_restarted_by_the_next_tick(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            i18n::init("en");
            link::init(
                link::Address::Socket("/nonexistent/kopuz.sock".into()),
                false,
                cx,
            )
            .expect("a link that has not connected yet");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
        let (page, cx) = cx.add_window_view(Integrations::new);
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        page.update(cx, |page, cx| {
            page.panels =
                cx.new(|cx| Query::new(&[], |_| async { Ok(Vec::<IntegrationPanel>::new()) }, cx));
            let seen = reads.clone();
            cx.observe(&page.panels, move |_, _, _| seen.set(seen.get() + 1))
                .detach();
        });

        // The executor has not run, so the first read is still in flight at the second tick.
        page.update(cx, |page, cx| page.read_panels(cx));
        page.update(cx, |page, cx| page.read_panels(cx));

        assert_eq!(reads.get(), 1, "the second tick left the read alone");
    }
}
