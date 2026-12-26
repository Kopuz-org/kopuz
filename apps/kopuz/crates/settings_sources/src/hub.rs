//! Kopuz Account (Kopuzer hub) settings card under Connectivity.

use api::{
    HubAccountKeyStatus, HubDeviceInfo, HubOauthProvider, HubPasskeyInfo, HubStatus, HubSyncStatus,
    JamControlPolicy, JamStatus, NoticeLevel, Table,
};
use components::ErrorBanner;
use components::format::{t, t_with};
use components::icons;
use components::settings::{SettingRow, toggle_row};
use components::style;
use config::{HubEdit, SettingsEdit};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputContentType, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled, Subscription, Window, div,
};
use link::Link;
use store::{ConfigModel, Notice, Notices, PlayerModel, Query};

use crate::ui;

fn provider_name(provider: HubOauthProvider) -> &'static str {
    match provider {
        HubOauthProvider::Google => "Google",
        HubOauthProvider::Apple => "Apple",
        HubOauthProvider::Facebook => "Facebook",
    }
}

pub struct HubAccount {
    status: Entity<Query<HubStatus>>,
    devices: Entity<Query<Vec<HubDeviceInfo>>>,
    passkeys: Entity<Query<Vec<HubPasskeyInfo>>>,
    jam: Entity<Query<JamStatus>>,
    sync: Entity<Query<HubSyncStatus>>,
    key: Entity<Query<HubAccountKeyStatus>>,
    hub_url: Entity<InputState>,
    email: Entity<InputState>,
    password: Entity<InputState>,
    display_name: Entity<InputState>,
    jam_invite: Entity<InputState>,
    recovery_input: Entity<InputState>,
    /// The recovery code while the user has it revealed.
    recovery_code: Option<SharedString>,
    register_mode: bool,
    busy: bool,
    error: Option<SharedString>,
    last_hub_url: String,
    _subscriptions: Vec<Subscription>,
}

impl HubAccount {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = ConfigModel::global(cx);
        let initial_url = config.read(cx).config().hub.hub_url.clone();
        let hub_url = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(config::DEFAULT_HUB_URL);
            input.set_value(initial_url.clone(), window, cx);
            input
        });
        let email = cx.new(|cx| InputState::new(window, cx).placeholder(t("hub_email")));
        let password = cx.new(|cx| InputState::new(window, cx).placeholder(t("password")));
        let display_name =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("hub_display_name")));
        let jam_invite =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("hub_jam_invite_code")));
        let recovery_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("hub_key_code_placeholder")));

        let status = cx.new(|cx| {
            Query::new(
                &[Table::Hub],
                |api| async move { api.hub_status().await },
                cx,
            )
        });
        let devices = cx.new(|cx| {
            Query::new(
                &[Table::Hub],
                |api| async move {
                    if api.hub_status().await?.signed_in {
                        api.hub_list_devices().await
                    } else {
                        Ok(Vec::new())
                    }
                },
                cx,
            )
        });
        let passkeys = cx.new(|cx| {
            Query::new(
                &[Table::Hub],
                |api| async move {
                    let status = api.hub_status().await?;
                    if status.signed_in && !config::is_public_hub(&status.hub_url) {
                        api.hub_list_passkeys().await
                    } else {
                        Ok(Vec::new())
                    }
                },
                cx,
            )
        });
        let jam = cx.new(|cx| {
            Query::new(
                &[Table::Hub],
                |api| async move { api.jam_status().await },
                cx,
            )
        });
        let sync = cx.new(|cx| {
            Query::new(
                &[Table::Hub],
                |api| async move { api.hub_sync_status().await },
                cx,
            )
        });
        let key = cx.new(|cx| {
            Query::new(
                &[Table::Hub],
                |api| async move { api.hub_account_key_status().await },
                cx,
            )
        });

        let subscriptions = vec![
            cx.observe(&status, |_, _, cx| cx.notify()),
            cx.observe(&devices, |_, _, cx| cx.notify()),
            cx.observe(&passkeys, |_, _, cx| cx.notify()),
            cx.observe(&jam, |_, _, cx| cx.notify()),
            cx.observe(&sync, |_, _, cx| cx.notify()),
            cx.observe(&key, |_, _, cx| cx.notify()),
            cx.observe(&PlayerModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe_in(&config, window, |this, config, window, cx| {
                let url = config.read(cx).config().hub.hub_url.clone();
                if url != this.last_hub_url {
                    this.last_hub_url = url.clone();
                    this.error = None;
                    this.recovery_code = None;
                    this.password
                        .update(cx, |state, cx| state.set_value("", window, cx));
                    this.recovery_input
                        .update(cx, |state, cx| state.set_value("", window, cx));
                    this.hub_url
                        .update(cx, |state, cx| state.set_value(url, window, cx));
                    this.refresh(cx);
                }
                cx.notify();
            }),
        ];

        Self {
            status,
            devices,
            passkeys,
            jam,
            sync,
            key,
            hub_url,
            email,
            password,
            display_name,
            jam_invite,
            recovery_input,
            recovery_code: None,
            register_mode: false,
            busy: false,
            error: None,
            last_hub_url: initial_url,
            _subscriptions: subscriptions,
        }
    }

    fn refresh(&self, cx: &mut App) {
        self.status.update(cx, |q, cx| q.refresh(cx));
        self.devices.update(cx, |q, cx| q.refresh(cx));
        self.passkeys.update(cx, |q, cx| q.refresh(cx));
        self.jam.update(cx, |q, cx| q.refresh(cx));
        self.sync.update(cx, |q, cx| q.refresh(cx));
        self.key.update(cx, |q, cx| q.refresh(cx));
    }

    fn create_key(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let call = Link::global(cx).call(|api| async move { api.hub_create_account_key().await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Err(error) = result {
                    this.error = Some(store::human(&error));
                }
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn import_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let code = self.recovery_input.read(cx).value().trim().to_string();
        if code.is_empty() {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let call = Link::global(cx)
            .call(move |api| async move { api.hub_import_account_key(code, false).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(_) => {
                        this.recovery_input
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        this.refresh(cx);
                    }
                    Err(error) => this.error = Some(store::human(&error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_recovery_code(&mut self, cx: &mut Context<Self>) {
        if self.recovery_code.take().is_some() {
            cx.notify();
            return;
        }
        let call = Link::global(cx).call(|api| async move { api.hub_export_account_key().await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(code) => this.recovery_code = Some(SharedString::from(code)),
                    Err(error) => Notices::failed(&error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sync_now(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let call = Link::global(cx).call(|api| async move { api.hub_sync_now().await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Err(error) = result {
                    Notices::failed(&error, cx);
                }
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn start_jam(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let call = Link::global(cx).call(|api| async move {
            api.jam_create(
                String::new(),
                JamControlPolicy::HostTransportSharedQueue,
                true,
            )
            .await
        });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Err(error) = result {
                    this.error = Some(store::human(&error));
                } else {
                    this.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn join_jam(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let code = self.jam_invite.read(cx).value().trim().to_string();
        if code.is_empty() {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let call = Link::global(cx).call(move |api| async move { api.jam_join(code).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(_) => {
                        this.jam_invite
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        this.refresh(cx);
                    }
                    Err(error) => {
                        this.error = Some(store::human(&error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn leave_jam(&mut self, cx: &mut Context<Self>) {
        let call = Link::global(cx).call(|api| async move { api.jam_leave().await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    Notices::failed(&error, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn add_current_to_jam(&mut self, cx: &mut Context<Self>) {
        let Some(key) = PlayerModel::global(cx)
            .read(cx)
            .track()
            .map(|t| t.key.clone())
        else {
            return;
        };
        let call = Link::global(cx)
            .call(move |api| async move { api.jam_enqueue(vec![key], false).await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    Notices::failed(&error, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn remove_from_jam(&mut self, entry_id: String, cx: &mut Context<Self>) {
        let call =
            Link::global(cx).call(move |api| async move { api.jam_remove_track(entry_id).await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    Notices::failed(&error, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn play_jam_track(&mut self, index: u32, cx: &mut Context<Self>) {
        let call = Link::global(cx)
            .call(move |api| async move { api.jam_set_playback(index, true, 0).await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    Notices::failed(&error, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn save_hub_url(&mut self, cx: &mut Context<Self>) {
        let value = self.hub_url.read(cx).value().trim().to_string();
        if value.is_empty() {
            return;
        }
        ConfigModel::edit(cx, SettingsEdit::Hub(HubEdit::HubUrl(value)));
    }

    fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let email = self.email.read(cx).value().trim().to_string();
        let password = self.password.read(cx).value().to_string();
        let display_name = self.display_name.read(cx).value().trim().to_string();
        let register = self.register_mode;
        self.busy = true;
        self.error = None;
        cx.notify();

        let call = Link::global(cx).call(move |api| async move {
            if register {
                api.hub_register(email, password, display_name).await
            } else {
                api.hub_login(email, password).await
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(_) => {
                        this.password
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        this.refresh(cx);
                    }
                    Err(error) => {
                        this.error = Some(SharedString::from(store::human(&error).to_string()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn oauth_login(&mut self, provider: HubOauthProvider, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();

        let call =
            Link::global(cx).call(move |api| async move { api.hub_oauth_login(provider).await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(auth) => {
                        if auth.linked_existing_account {
                            Notices::push(
                                Notice::new(NoticeLevel::Info, t("hub_linked_existing_account")),
                                cx,
                            );
                        }
                        this.refresh(cx);
                    }
                    Err(error) => {
                        this.error = Some(SharedString::from(store::human(&error).to_string()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn logout(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();

        let call = Link::global(cx).call(|api| async move { api.hub_logout(None).await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(()) => this.refresh(cx),
                    Err(error) => Notices::failed(&error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn revoke_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        let call =
            Link::global(cx).call(move |api| async move { api.hub_revoke_device(device_id).await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.refresh(cx),
                Err(error) => Notices::failed(&error, cx),
            });
        })
        .detach();
    }

    fn delete_passkey(&mut self, passkey_id: String, cx: &mut Context<Self>) {
        let call = Link::global(cx)
            .call(move |api| async move { api.hub_delete_passkey(passkey_id).await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.refresh(cx),
                Err(error) => Notices::failed(&error, cx),
            });
        })
        .detach();
    }

    fn signed_out_view(&self, public: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy;
        let register = self.register_mode;
        v_flex()
            .w_full()
            .gap_3()
            .child(Input::new(&self.email).disabled(busy))
            .when(register, |form| {
                form.child(Input::new(&self.display_name).disabled(busy))
            })
            .child(
                Input::new(&self.password)
                    .content_type(InputContentType::Password)
                    .mask_toggle()
                    .disabled(busy),
            )
            .when_some(self.error.clone(), |form, message| {
                form.child(ErrorBanner::new(message))
            })
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(components::phone::touch_height(
                        Button::new("hub-toggle-mode")
                            .ghost()
                            .small()
                            .disabled(busy)
                            .label(if register {
                                t("hub_switch_to_login")
                            } else {
                                t("hub_switch_to_register")
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.register_mode = !this.register_mode;
                                this.error = None;
                                cx.notify();
                            })),
                        cx,
                    ))
                    .child(components::phone::touch_height(
                        Button::new("hub-submit-password")
                            .primary()
                            .small()
                            .loading(busy)
                            .disabled(busy)
                            .label(if busy {
                                t("hub_signing_in")
                            } else if register {
                                t("hub_create_account")
                            } else {
                                t("hub_sign_in")
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_password(window, cx);
                            })),
                        cx,
                    )),
            )
            .when(!public, |panel| {
                panel.child(
                    h_flex().w_full().gap_2().flex_wrap().children(
                        [
                            HubOauthProvider::Google,
                            HubOauthProvider::Apple,
                            HubOauthProvider::Facebook,
                        ]
                        .into_iter()
                        .map(|provider| {
                            let name = provider_name(provider);
                            components::phone::touch_height(
                                Button::new(SharedString::from(format!("hub-oauth-{name}")))
                                    .custom(style::soft_button(cx.theme().foreground, cx))
                                    .small()
                                    .disabled(busy)
                                    .label(t_with(
                                        "hub_continue_with",
                                        &[("provider", name.into())],
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.oauth_login(provider, cx);
                                    })),
                                cx,
                            )
                        }),
                    ),
                )
            })
    }

    fn signed_in_view(
        &self,
        status: &HubStatus,
        public: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy = self.busy;
        let user = status.user.clone().unwrap_or_default();
        let heading = if user.display_name.is_empty() {
            user.email.clone()
        } else {
            user.display_name.clone()
        };
        let devices = self.devices.read(cx).value().cloned().unwrap_or_default();
        let passkeys = self.passkeys.read(cx).value().cloned().unwrap_or_default();

        v_flex()
            .w_full()
            .gap_4()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(ui::label(SharedString::from(heading)))
                            .when(!user.email.is_empty(), |col| {
                                col.child(ui::hint(SharedString::from(user.email.clone()), cx))
                            }),
                    )
                    .child(components::phone::touch_height(
                        Button::new("hub-sign-out")
                            .outline()
                            .small()
                            .disabled(busy)
                            .label(t("hub_sign_out"))
                            .on_click(cx.listener(|this, _, _, cx| this.logout(cx))),
                        cx,
                    )),
            )
            .when(!public && !user.linked_identities.is_empty(), |panel| {
                let names = user
                    .linked_identities
                    .iter()
                    .map(|id| provider_name(id.provider))
                    .collect::<Vec<_>>()
                    .join(", ");
                panel.child(ui::hint(
                    SharedString::from(format!("{}: {names}", t("hub_linked_accounts"))),
                    cx,
                ))
            })
            .child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(ui::label(t("hub_devices")))
                    .when(devices.is_empty(), |list| {
                        list.child(ui::hint(t("hub_no_devices"), cx))
                    })
                    .children(devices.into_iter().map(|device| {
                        let id = device.device_id.clone();
                        let subtitle = if device.is_current {
                            format!("{} · {}", device.platform, t("hub_this_device"))
                        } else {
                            device.platform.clone()
                        };
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(ui::label(SharedString::from(device.name)))
                                    .child(ui::hint(SharedString::from(subtitle), cx)),
                            )
                            .child(components::phone::touch_height(
                                Button::new(SharedString::from(format!("hub-revoke-{id}")))
                                    .outline()
                                    .small()
                                    .label(t("hub_revoke_device"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.revoke_device(id.clone(), cx);
                                    })),
                                cx,
                            ))
                    })),
            )
            .when(!public, |panel| {
                panel.child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(ui::label(t("hub_passkeys")))
                        .when(passkeys.is_empty(), |list| {
                            list.child(ui::hint(t("hub_no_passkeys"), cx))
                        })
                        .children(passkeys.into_iter().map(|passkey| {
                            let id = passkey.id.clone();
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(ui::label(SharedString::from(passkey.name)))
                                .child(components::phone::touch_height(
                                    Button::new(SharedString::from(format!("hub-del-pk-{id}")))
                                        .outline()
                                        .small()
                                        .label(t("delete"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.delete_passkey(id.clone(), cx);
                                        })),
                                    cx,
                                ))
                        })),
                )
            })
    }
}

impl Render for HubAccount {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = ConfigModel::global(cx).read(cx);
        let hub_cfg = cfg.config().hub.clone();
        let public = config::is_public_hub(&hub_cfg.hub_url);
        let url_locked = cfg.is_locked("hub_url");
        let status = self.status.read(cx).value().cloned().unwrap_or_default();

        let url_row = SettingRow::new(t("hub_server_url"))
            .bind("hub_url", cx)
            .description(t("hub_server_url_description"))
            .stacked()
            .control(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.hub_url).disabled(url_locked)),
                    )
                    .child(components::phone::touch_height(
                        Button::new("hub-save-url")
                            .custom(style::soft_button(cx.theme().foreground, cx))
                            .small()
                            .disabled(url_locked)
                            .label(t("save"))
                            .on_click(cx.listener(|this, _, _, cx| this.save_hub_url(cx))),
                        cx,
                    )),
            );

        let key_status = self.key.read(cx).value().cloned().unwrap_or_default();
        let sync_status = self.sync.read(cx).value().cloned().unwrap_or_default();
        let sync_summary: SharedString = if !hub_cfg.hub_sync_enabled {
            t("hub_sync_status_off")
        } else if !status.signed_in {
            t("source_signed_out")
        } else if !key_status.present {
            t("hub_key_needed")
        } else if sync_status.syncing {
            t("hub_sync_status_syncing")
        } else if sync_status.pending_ops > 0 {
            t_with(
                "hub_sync_status_pending",
                &[("count", (sync_status.pending_ops as i64).into())],
            )
        } else {
            t("hub_sync_status_synced")
        };

        let sync_row = toggle_row(
            "hub_sync_enabled",
            t("hub_sync_enabled"),
            hub_cfg.hub_sync_enabled,
            ConfigModel::writer(|on| SettingsEdit::Hub(HubEdit::HubSyncEnabled(on))),
        )
        .description(sync_summary)
        .bind("hub_sync_enabled", cx);

        let sync_action_row = status.signed_in.then(|| {
            h_flex()
                .w_full()
                .items_center()
                .justify_end()
                .gap_2()
                .children(
                    sync_status
                        .last_error
                        .clone()
                        .map(|err| ErrorBanner::new(SharedString::from(err))),
                )
                .child(components::phone::touch_height(
                    Button::new("hub-sync-now")
                        .outline()
                        .small()
                        .disabled(self.busy || sync_status.syncing)
                        .label(t("hub_sync_now"))
                        .on_click(cx.listener(|this, _, _, cx| this.sync_now(cx))),
                    cx,
                ))
        });

        let remote_key = if public {
            "hub_public_remote_control_enabled"
        } else {
            "hub_remote_control_enabled"
        };
        let remote_row = toggle_row(
            remote_key,
            t("hub_remote_control_enabled"),
            hub_cfg.remote_control_enabled(),
            ConfigModel::writer(move |on| {
                SettingsEdit::Hub(if public {
                    HubEdit::HubPublicRemoteControlEnabled(on)
                } else {
                    HubEdit::HubRemoteControlEnabled(on)
                })
            }),
        )
        .bind(remote_key, cx);

        let account_card = ui::card(cx)
            .when(public, |card| card.child(ui::label(t("hub_public_title"))))
            .child(ui::hint(
                if public {
                    t("hub_public_description")
                } else {
                    t("hub_account_description")
                },
                cx,
            ))
            .child(if status.signed_in {
                self.signed_in_view(&status, public, cx).into_any_element()
            } else {
                self.signed_out_view(public, cx).into_any_element()
            });

        let key_card = status.signed_in.then(|| {
            let mut card = ui::card(cx).child(ui::label(t("hub_key_title")));
            if key_status.present {
                card = card.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(ui::hint(
                            t_with(
                                "hub_key_fingerprint",
                                &[("fingerprint", key_status.fingerprint.clone().into())],
                            ),
                            cx,
                        ))
                        .child(components::phone::touch_height(
                            Button::new("hub-key-reveal")
                                .outline()
                                .small()
                                .label(if self.recovery_code.is_some() {
                                    t("hub_key_hide")
                                } else {
                                    t("hub_key_show")
                                })
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.toggle_recovery_code(cx)),
                                ),
                            cx,
                        )),
                );
                if let Some(code) = self.recovery_code.clone() {
                    let copied = code.to_string();
                    card = card.child(ui::hint(t("hub_key_code_hint"), cx)).child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .child(code),
                            )
                            .child(components::phone::touch_height(
                                Button::new("hub-key-copy")
                                    .outline()
                                    .small()
                                    .label(t("hub_key_copy"))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copied.clone(),
                                        ));
                                        Notices::push(
                                            Notice::new(NoticeLevel::Info, t("hub_key_copied")),
                                            cx,
                                        );
                                    }),
                                cx,
                            )),
                    );
                }
            } else {
                card = card
                    .child(ui::hint(
                        if public {
                            t("hub_public_key_missing")
                        } else {
                            t("hub_key_missing")
                        },
                        cx,
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(components::phone::touch_height(
                                Button::new("hub-key-create")
                                    .custom(style::soft_button(cx.theme().foreground, cx))
                                    .small()
                                    .disabled(self.busy)
                                    .label(t("hub_key_create"))
                                    .on_click(cx.listener(|this, _, _, cx| this.create_key(cx))),
                                cx,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.recovery_input)),
                            )
                            .child(components::phone::touch_height(
                                Button::new("hub-key-import")
                                    .outline()
                                    .small()
                                    .disabled(self.busy)
                                    .label(t("hub_key_import"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.import_key(window, cx)
                                    })),
                                cx,
                            )),
                    );
            }
            card
        });

        let jam_status = self.jam.read(cx).value().cloned().unwrap_or_default();
        let has_track = PlayerModel::global(cx).read(cx).track().is_some();
        let jam_card = (status.signed_in && !public).then(|| {
            let mut card = ui::card(cx)
                .child(ui::label(t("hub_jam")))
                .child(ui::hint(t("hub_jam_description"), cx));
            if let Some(err) = jam_status.last_error.clone() {
                card = card.child(ErrorBanner::new(SharedString::from(err)));
            }
            if let Some(room) = jam_status.active {
                let invite_url = room.invite_url.clone();
                let members_summary = room
                    .members
                    .iter()
                    .map(|m| m.display_name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                card = card
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(ui::label(SharedString::from(room.name.clone())))
                                    .child(ui::hint(
                                        SharedString::from(format!(
                                            "{} · {}",
                                            room.invite_code, room.invite_url
                                        )),
                                        cx,
                                    )),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(components::phone::touch_height(
                                        Button::new("hub-jam-copy")
                                            .outline()
                                            .small()
                                            .label(t("hub_jam_copy_invite"))
                                            .on_click(move |_, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    invite_url.clone(),
                                                ));
                                                Notices::push(
                                                    Notice::new(
                                                        NoticeLevel::Info,
                                                        t("hub_jam_invite_copied"),
                                                    ),
                                                    cx,
                                                );
                                            }),
                                        cx,
                                    ))
                                    .child(components::phone::touch_height(
                                        Button::new("hub-jam-leave")
                                            .outline()
                                            .small()
                                            .label(t("hub_jam_leave"))
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.leave_jam(cx)),
                                            ),
                                        cx,
                                    )),
                            ),
                    )
                    .child(ui::hint(
                        SharedString::from(format!(
                            "{}: {} ({})",
                            t("hub_jam_members"),
                            room.members.len(),
                            members_summary
                        )),
                        cx,
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(ui::hint(
                                SharedString::from(format!(
                                    "{}: {}",
                                    t("hub_jam_queue"),
                                    room.playback.queue.len()
                                )),
                                cx,
                            ))
                            .child(components::phone::touch_height(
                                Button::new("hub-jam-add-current")
                                    .outline()
                                    .small()
                                    .disabled(
                                        !has_track
                                            || (!room.is_host
                                                && room.policy == JamControlPolicy::HostOnly),
                                    )
                                    .label(t("hub_jam_add_current"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.add_current_to_jam(cx)),
                                    ),
                                cx,
                            )),
                    )
                    .when(!room.playback.queue.is_empty(), |card| {
                        let current_index = room.playback.current_index as usize;
                        let can_transport =
                            room.is_host || room.policy == JamControlPolicy::Everyone;
                        let can_edit_queue =
                            room.is_host || room.policy != JamControlPolicy::HostOnly;
                        card.child(v_flex().w_full().gap_1().children(
                            room.playback.queue.iter().enumerate().map(|(idx, track)| {
                                let entry_id = track.entry_id.clone();
                                let active = idx == current_index;
                                let title = if track.artist.is_empty() {
                                    track.title.clone()
                                } else {
                                    format!("{} — {}", track.title, track.artist)
                                };
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(style::radius_lg())
                                    .when(active, |row| row.bg(style::accent(style::PLAYING, cx)))
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "hub-jam-play-{idx}"
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .disabled(!can_transport)
                                        .icon(icons::icon(icons::PLAY))
                                        .label(SharedString::from(title))
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.play_jam_track(idx as u32, cx);
                                            }),
                                        ),
                                    )
                                    .when(can_edit_queue, |row| {
                                        row.child(
                                            Button::new(SharedString::from(format!(
                                                "hub-jam-remove-{idx}"
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(icons::icon(icons::CLOSE))
                                            .tooltip(t("remove"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.remove_from_jam(entry_id.clone(), cx);
                                            })),
                                        )
                                    })
                            }),
                        ))
                    });
            } else {
                card = card.child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(components::phone::touch_height(
                            Button::new("hub-jam-start")
                                .custom(style::soft_button(cx.theme().foreground, cx))
                                .small()
                                .disabled(self.busy)
                                .label(t("hub_jam_start"))
                                .on_click(cx.listener(|this, _, _, cx| this.start_jam(cx))),
                            cx,
                        ))
                        .child(div().flex_1().min_w_0().child(Input::new(&self.jam_invite)))
                        .child(components::phone::touch_height(
                            Button::new("hub-jam-join")
                                .outline()
                                .small()
                                .disabled(self.busy)
                                .label(t("hub_jam_join"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.join_jam(window, cx)),
                                ),
                            cx,
                        )),
                );
            }
            card
        });

        ui::section(t("hub_account"))
            .child(account_card)
            .children(key_card)
            .children(jam_card)
            .child(url_row)
            .child(sync_row)
            .children(sync_action_row)
            .child(remote_row)
    }
}
