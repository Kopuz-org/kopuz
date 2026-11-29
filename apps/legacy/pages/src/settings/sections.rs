use components::settings_items::{
    AppSelect, ChannelModeSelector, DeviceChangeBehaviorSelector, EqualizerPanel, GainSlider,
    ReplayGainModeSelector, SampleRateModeSelector, SettingItem, SettingsGroup, SettingsSection,
    StreamQualitySelector, ToggleSetting,
};
use config::{
    HubEdit, LYRICS_OFFSET_LIMIT_MS, LibraryEdit, LyricsEdit, OfflineQuality, PlaybackEdit,
    ReplayGainMode, Settings, SettingsEdit,
};
use dioxus::prelude::*;
use hooks::use_player_controller::PlayerController;

fn lyrics_offset_edit(value: &str) -> Option<SettingsEdit> {
    let value = value.parse::<i32>().ok()?;
    Some(SettingsEdit::Lyrics(LyricsEdit::LyricsOffsetMs(
        value.clamp(-LYRICS_OFFSET_LIMIT_MS, LYRICS_OFFSET_LIMIT_MS),
    )))
}

fn crossfade_edit(value: &str) -> Option<SettingsEdit> {
    let value = value.parse::<u8>().ok()?;
    Some(SettingsEdit::Playback(PlaybackEdit::CrossfadeSeconds(
        value.min(12),
    )))
}

fn volume_scroll_step_edit(value: &str) -> Option<SettingsEdit> {
    let pct = value.parse::<i32>().ok()?.clamp(1, 50);
    Some(SettingsEdit::Playback(PlaybackEdit::VolumeScrollStep(
        pct as f32 / 100.0,
    )))
}

/// "System default" (the empty id) first, then every device; a chosen device that is unplugged still shows as itself.
fn output_device_options(
    devices: &[api::OutputDevice],
    current: Option<&str>,
) -> Vec<(String, String)> {
    let mut options = vec![(String::new(), i18n::t("output_device_system_default"))];
    options.extend(
        devices
            .iter()
            .map(|device| (device.id.clone(), device.name.clone())),
    );
    if let Some(current) = current
        && !devices.iter().any(|device| device.id == current)
    {
        options.push((current.to_string(), current.to_string()));
    }
    options
}

/// Only a device the daemon can hold alone offers exclusive output; one left on stays so it can be turned off.
fn offers_exclusive(devices: &[api::OutputDevice], playback: &config::Playback) -> bool {
    playback.exclusive_output
        || devices
            .iter()
            .any(|device| device.exclusive && Some(&device.id) == playback.output_device.as_ref())
}

#[component]
pub(super) fn ConnectivitySection(settings: Signal<Settings>) -> Element {
    let changed = use_signal(|| 0u64);
    let mut integrations = hooks::integrations::use_integrations();
    use_effect(move || {
        let _ = changed();
        integrations.restart();
    });
    let listed = integrations.read().clone().unwrap_or_default();
    let offline = hooks::sources::use_shared_network_status()
        .read()
        .offline_mode
        .is_on();
    rsx! {
        div { class: "space-y-6",
            HubAccountSection { settings }
            SettingsSection { title: i18n::t("connectivity").to_string(),
                p { class: "px-5 py-2.5 text-sm text-white/60 text-pretty",
                    "{i18n::t(\"offline_mode_description\")}"
                }
                SettingItem {
                    title: i18n::t("offline_mode").to_string(),
                    control: rsx! {
                        ToggleSetting {
                            enabled: offline,
                            on_change: move |on: bool| {
                                let done = i18n::t(if on { "offline_mode_on" } else { "offline_mode_off" });
                                hooks::sources::set_offline_mode(on, done);
                            },
                        }
                    }
                }
                for integration in listed.into_iter() {
                    IntegrationRows { key: "{integration.id}", integration, changed }
                }
            }
        }
    }
}

fn hub_provider_name(provider: api::HubOauthProvider) -> &'static str {
    match provider {
        api::HubOauthProvider::Google => "Google",
        api::HubOauthProvider::Apple => "Apple",
        api::HubOauthProvider::Facebook => "Facebook",
    }
}

#[component]
fn HubAccountSection(settings: Signal<Settings>) -> Element {
    let edits = hooks::settings::use_settings();
    let done = use_signal(|| 0u64);
    let busy = use_signal(|| false);
    let mut register_mode = use_signal(|| false);
    let mut email = use_signal(String::new);
    let mut display_name = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut jam_invite = use_signal(String::new);
    let mut recovery_input = use_signal(String::new);
    let recovery_code = use_signal(|| None::<String>);
    let mut hub_url_input = use_signal(|| settings.read().hub.hub_url.clone());

    let mut status_res = hooks::hub::use_hub_status();
    let status = status_res.read().clone().unwrap_or_default();
    let mut devices_res = hooks::hub::use_hub_devices(status.signed_in);
    let mut passkeys_res = hooks::hub::use_hub_passkeys(status.signed_in);
    let mut jam_res = hooks::hub::use_jam_status();
    let mut sync_res = hooks::hub::use_hub_sync_status();
    let mut key_res = hooks::hub::use_hub_account_key();

    use_effect(move || {
        let _ = done();
        status_res.restart();
        devices_res.restart();
        passkeys_res.restart();
        jam_res.restart();
        sync_res.restart();
        key_res.restart();
    });

    let devices = devices_res.read().clone().unwrap_or_default();
    let passkeys = passkeys_res.read().clone().unwrap_or_default();
    let jam_status = jam_res.read().clone().unwrap_or_default();
    let sync_status = sync_res.read().clone().unwrap_or_default();
    let key_status = key_res.read().clone().unwrap_or_default();
    let hub_cfg = settings.read().hub.clone();

    rsx! {
        SettingsSection { title: i18n::t("hub_account").to_string(),
            p { class: "px-5 py-2.5 text-sm text-white/60 text-pretty",
                "{i18n::t(\"hub_account_description\")}"
            }
            if status.signed_in {
                {
                    let user = status.user.clone().unwrap_or_default();
                    let heading = if user.display_name.is_empty() {
                        user.email.clone()
                    } else {
                        user.display_name.clone()
                    };
                    let linked_names = user
                        .linked_identities
                        .iter()
                        .map(|id| hub_provider_name(id.provider))
                        .collect::<Vec<_>>()
                        .join(", ");
                    rsx! {
                        div { class: "px-5 py-3 space-y-4",
                            div { class: "flex items-center justify-between gap-3",
                                div {
                                    div { class: "text-sm font-medium text-white", "{heading}" }
                                    if !user.email.is_empty() {
                                        div { class: "text-xs text-white/60", "{user.email}" }
                                    }
                                    if !linked_names.is_empty() {
                                        div { class: "text-xs text-white/50 mt-1",
                                            "{i18n::t(\"hub_linked_accounts\")}: {linked_names}"
                                        }
                                    }
                                }
                                button {
                                    class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-1.5 rounded-xl text-sm transition-colors",
                                    disabled: busy(),
                                    onclick: move |_| hooks::hub::logout(busy, done),
                                    "{i18n::t(\"hub_sign_out\")}"
                                }
                            }
                            div { class: "space-y-2",
                                div { class: "text-xs font-medium uppercase tracking-wider text-white/50",
                                    "{i18n::t(\"hub_devices\")}"
                                }
                                if devices.is_empty() {
                                    p { class: "text-xs text-white/50", "{i18n::t(\"hub_no_devices\")}" }
                                } else {
                                    for device in devices.into_iter() {
                                        {
                                            let dev_id = device.device_id.clone();
                                            let subtitle = if device.is_current {
                                                format!("{} · {}", device.platform, i18n::t("hub_this_device"))
                                            } else {
                                                device.platform.clone()
                                            };
                                            rsx! {
                                                div {
                                                    key: "{device.device_id}",
                                                    class: "flex items-center justify-between gap-3 py-1",
                                                    div {
                                                        div { class: "text-sm text-white", "{device.name}" }
                                                        div { class: "text-xs text-white/60", "{subtitle}" }
                                                    }
                                                    button {
                                                        class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-2.5 py-1 rounded-lg text-xs transition-colors",
                                                        onclick: move |_| hooks::hub::revoke_device(dev_id.clone(), done),
                                                        "{i18n::t(\"hub_revoke_device\")}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "space-y-2",
                                div { class: "text-xs font-medium uppercase tracking-wider text-white/50",
                                    "{i18n::t(\"hub_passkeys\")}"
                                }
                                if passkeys.is_empty() {
                                    p { class: "text-xs text-white/50", "{i18n::t(\"hub_no_passkeys\")}" }
                                } else {
                                    for passkey in passkeys.into_iter() {
                                        {
                                            let pk_id = passkey.id.clone();
                                            rsx! {
                                                div {
                                                    key: "{passkey.id}",
                                                    class: "flex items-center justify-between gap-3 py-1",
                                                    div { class: "text-sm text-white", "{passkey.name}" }
                                                    button {
                                                        class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-2.5 py-1 rounded-lg text-xs transition-colors",
                                                        onclick: move |_| hooks::hub::delete_passkey(pk_id.clone(), done),
                                                        "{i18n::t(\"delete\")}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "space-y-2 pt-2 border-t border-white/10",
                                div { class: "text-xs font-medium uppercase tracking-wider text-white/50",
                                    "{i18n::t(\"hub_key_title\")}"
                                }
                                if key_status.present {
                                    div { class: "flex items-center justify-between gap-3 py-1",
                                        span { class: "text-xs text-white/60",
                                            "{i18n::t_with(\"hub_key_fingerprint\", &[(\"fingerprint\", key_status.fingerprint.clone().into())])}"
                                        }
                                        button {
                                            r#type: "button",
                                            class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-1.5 rounded-xl text-xs transition-colors",
                                            onclick: move |_| hooks::hub::toggle_recovery_code(recovery_code),
                                            if recovery_code.read().is_some() {
                                                "{i18n::t(\"hub_key_hide\")}"
                                            } else {
                                                "{i18n::t(\"hub_key_show\")}"
                                            }
                                        }
                                    }
                                    if let Some(code) = recovery_code.read().clone() {
                                        p { class: "text-xs text-white/60", "{i18n::t(\"hub_key_code_hint\")}" }
                                        p { class: "font-mono text-sm text-white select-all break-all", "{code}" }
                                    }
                                } else {
                                    p { class: "text-xs text-white/60", "{i18n::t(\"hub_key_missing\")}" }
                                    div { class: "flex flex-wrap items-center gap-2",
                                        button {
                                            r#type: "button",
                                            class: "app-button-tonal bg-white/15 hover:bg-white/25 text-white px-3 py-1.5 rounded-xl text-xs transition-colors",
                                            disabled: busy(),
                                            onclick: move |_| hooks::hub::create_account_key(busy, done),
                                            "{i18n::t(\"hub_key_create\")}"
                                        }
                                        input {
                                            r#type: "text",
                                            class: "flex-1 min-w-[160px] bg-white/10 border border-white/10 rounded-xl px-3 py-1.5 text-xs text-white placeholder-white/40 font-mono",
                                            placeholder: i18n::t("hub_key_code_placeholder"),
                                            value: "{recovery_input}",
                                            disabled: busy(),
                                            oninput: move |evt| recovery_input.set(evt.value()),
                                        }
                                        button {
                                            r#type: "button",
                                            class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-1.5 rounded-xl text-xs transition-colors",
                                            disabled: busy() || recovery_input.read().trim().is_empty(),
                                            onclick: move |_| {
                                                let code = recovery_input.read().trim().to_string();
                                                recovery_input.set(String::new());
                                                hooks::hub::import_account_key(code, busy, done);
                                            },
                                            "{i18n::t(\"hub_key_import\")}"
                                        }
                                    }
                                }
                            }

                            div { class: "space-y-2 pt-2 border-t border-white/10",
                                div { class: "text-xs font-medium uppercase tracking-wider text-white/50",
                                    "{i18n::t(\"hub_jam\")}"
                                }
                                p { class: "text-xs text-white/60", "{i18n::t(\"hub_jam_description\")}" }
                                if let Some(err) = jam_status.last_error.clone() {
                                    p { class: "text-xs text-red-400", "{err}" }
                                }
                                if let Some(room) = jam_status.active.clone() {
                                    div { class: "flex items-center justify-between gap-3 py-1",
                                        div {
                                            div { class: "text-sm text-white", "{room.name}" }
                                            div { class: "text-xs text-white/60",
                                                "{room.invite_code} · {room.invite_url}"
                                            }
                                            div { class: "text-xs text-white/50 mt-0.5",
                                                "{i18n::t(\"hub_jam_members\")}: {room.members.len()} · {i18n::t(\"hub_jam_queue\")}: {room.playback.queue.len()}"
                                            }
                                        }
                                        button {
                                            class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-1.5 rounded-xl text-xs transition-colors",
                                            onclick: move |_| hooks::hub::jam_leave(done),
                                            "{i18n::t(\"hub_jam_leave\")}"
                                        }
                                    }
                                } else {
                                    div { class: "flex flex-wrap items-center gap-2",
                                        button {
                                            class: "app-button-tonal bg-white/15 hover:bg-white/25 text-white px-3 py-1.5 rounded-xl text-xs transition-colors",
                                            disabled: busy(),
                                            onclick: move |_| hooks::hub::jam_create(busy, done),
                                            "{i18n::t(\"hub_jam_start\")}"
                                        }
                                        input {
                                            r#type: "text",
                                            class: "flex-1 min-w-[160px] bg-white/10 border border-white/10 rounded-xl px-3 py-1.5 text-xs text-white placeholder-white/40",
                                            placeholder: i18n::t("hub_jam_invite_code"),
                                            value: "{jam_invite}",
                                            disabled: busy(),
                                            oninput: move |evt| jam_invite.set(evt.value()),
                                        }
                                        button {
                                            class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-1.5 rounded-xl text-xs transition-colors",
                                            disabled: busy() || jam_invite.read().trim().is_empty(),
                                            onclick: move |_| {
                                                let code = jam_invite.read().trim().to_string();
                                                jam_invite.set(String::new());
                                                hooks::hub::jam_join(code, busy, done);
                                            },
                                            "{i18n::t(\"hub_jam_join\")}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                div { class: "px-5 py-3 space-y-3",
                    input {
                        r#type: "email",
                        class: "w-full bg-white/10 border border-white/10 rounded-xl px-3 py-2 text-sm text-white placeholder-white/40",
                        placeholder: i18n::t("hub_email"),
                        value: "{email}",
                        disabled: busy(),
                        oninput: move |evt| email.set(evt.value()),
                    }
                    if register_mode() {
                        input {
                            r#type: "text",
                            class: "w-full bg-white/10 border border-white/10 rounded-xl px-3 py-2 text-sm text-white placeholder-white/40",
                            placeholder: i18n::t("hub_display_name"),
                            value: "{display_name}",
                            disabled: busy(),
                            oninput: move |evt| display_name.set(evt.value()),
                        }
                    }
                    input {
                        r#type: "password",
                        class: "w-full bg-white/10 border border-white/10 rounded-xl px-3 py-2 text-sm text-white placeholder-white/40",
                        placeholder: i18n::t("password"),
                        value: "{password}",
                        disabled: busy(),
                        oninput: move |evt| password.set(evt.value()),
                    }
                    div { class: "flex items-center justify-between gap-2 flex-wrap",
                        button {
                            r#type: "button",
                            class: "text-xs text-white/60 hover:text-white transition-colors",
                            disabled: busy(),
                            onclick: move |_| register_mode.toggle(),
                            if register_mode() {
                                "{i18n::t(\"hub_switch_to_login\")}"
                            } else {
                                "{i18n::t(\"hub_switch_to_register\")}"
                            }
                        }
                        button {
                            r#type: "button",
                            class: "app-button-primary px-4 py-2 rounded-xl text-sm font-medium",
                            disabled: busy(),
                            onclick: move |_| {
                                let e = email();
                                let p = password();
                                let d = display_name();
                                password.set(String::new());
                                if register_mode() {
                                    hooks::hub::register_password(e, p, d, busy, done);
                                } else {
                                    hooks::hub::login_password(e, p, busy, done);
                                }
                            },
                            if busy() {
                                "{i18n::t(\"hub_signing_in\")}"
                            } else if register_mode() {
                                "{i18n::t(\"hub_create_account\")}"
                            } else {
                                "{i18n::t(\"hub_sign_in\")}"
                            }
                        }
                    }
                    div { class: "flex items-center gap-2 flex-wrap pt-1",
                        for provider in [
                            api::HubOauthProvider::Google,
                            api::HubOauthProvider::Apple,
                            api::HubOauthProvider::Facebook,
                        ] {
                            {
                                let name = hub_provider_name(provider);
                                let label = i18n::t_with("hub_continue_with", &[("provider", name.into())]);
                                rsx! {
                                    button {
                                        key: "{name}",
                                        r#type: "button",
                                        class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-1.5 rounded-xl text-xs transition-colors",
                                        disabled: busy(),
                                        onclick: move |_| {
                                            hooks::hub::login_oauth(
                                                provider,
                                                i18n::t("hub_linked_existing_account"),
                                                busy,
                                                done,
                                            );
                                        },
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            p { class: "px-5 pt-2 text-xs text-white/60 text-pretty",
                "{i18n::t(\"hub_server_url_description\")}"
            }
            SettingItem {
                title: i18n::t("hub_server_url").to_string(),
                config_key: "hub_url",
                control: rsx! {
                    div { class: "flex items-center gap-2",
                        input {
                            r#type: "url",
                            class: "bg-white/10 border border-white/10 rounded-xl px-3 py-1.5 text-sm text-white w-56",
                            placeholder: config::DEFAULT_HUB_URL,
                            value: "{hub_url_input}",
                            oninput: move |evt| hub_url_input.set(evt.value()),
                        }
                        button {
                            r#type: "button",
                            class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-1.5 rounded-xl text-sm transition-colors",
                            onclick: move |_| {
                                let url = hub_url_input().trim().to_string();
                                if !url.is_empty() {
                                    edits.edit(SettingsEdit::Hub(HubEdit::HubUrl(url)));
                                }
                            },
                            "{i18n::t(\"save\")}"
                        }
                    }
                }
            }
            SettingItem {
                title: i18n::t("hub_sync_enabled").to_string(),
                config_key: "hub_sync_enabled",
                control: rsx! {
                    div { class: "flex items-center gap-3",
                        if status.signed_in {
                            span { class: "text-xs text-white/50",
                                if !hub_cfg.hub_sync_enabled {
                                    "{i18n::t(\"hub_sync_status_off\")}"
                                } else if !key_status.present {
                                    "{i18n::t(\"hub_key_needed\")}"
                                } else if sync_status.syncing {
                                    "{i18n::t(\"hub_sync_status_syncing\")}"
                                } else if sync_status.pending_ops > 0 {
                                    "{i18n::t_with(\"hub_sync_status_pending\", &[(\"count\", (sync_status.pending_ops as i64).into())])}"
                                } else {
                                    "{i18n::t(\"hub_sync_status_synced\")}"
                                }
                            }
                            button {
                                r#type: "button",
                                class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-2.5 py-1 rounded-lg text-xs transition-colors",
                                disabled: busy() || sync_status.syncing,
                                onclick: move |_| hooks::hub::sync_now(busy, done),
                                "{i18n::t(\"hub_sync_now\")}"
                            }
                        }
                        ToggleSetting {
                            enabled: hub_cfg.hub_sync_enabled,
                            on_change: move |on: bool| {
                                edits.edit(SettingsEdit::Hub(HubEdit::HubSyncEnabled(on)));
                            },
                        }
                    }
                }
            }
            SettingItem {
                title: i18n::t("hub_remote_control_enabled").to_string(),
                config_key: "hub_remote_control_enabled",
                control: rsx! {
                    ToggleSetting {
                        enabled: hub_cfg.hub_remote_control_enabled,
                        on_change: move |on: bool| {
                            edits.edit(SettingsEdit::Hub(HubEdit::HubRemoteControlEnabled(on)));
                        },
                    }
                }
            }
        }
    }
}

/// One integration: its fields, and the button that connects it where
/// filling the fields in is not the whole of it.
#[component]
fn IntegrationRows(integration: api::IntegrationInfo, changed: Signal<u64>) -> Element {
    let name = components::forms::text(&integration.name);
    let id = integration.id.clone();
    let connect_id = integration.id.clone();
    rsx! {
        components::forms::schema_form::SchemaForm {
            fields: integration.fields.clone(),
            values: Vec::new(),
            settled: true,
            on_change: move |value: api::FieldValue| {
                hooks::integrations::set_settings(id.clone(), vec![value], changed);
            },
        }
        if integration.connect == api::ConnectKind::WebSignIn {
            SettingItem {
                title: name.clone(),
                control: rsx! {
                    button {
                        class: if integration.configured {
                            "app-button-tonal bg-green-500/20 text-green-300 px-3 py-2 rounded-xl text-sm transition-colors"
                        } else {
                            "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-2 rounded-xl text-sm transition-colors"
                        },
                        onclick: move |_| {
                            hooks::integrations::authenticate(connect_id.clone(), changed);
                        },
                        if integration.configured {
                            "{i18n::t_with(\"integration_connected\", &[(\"name\", name.clone().into())])}"
                        } else {
                            "{i18n::t_with(\"integration_connect\", &[(\"name\", name.clone().into())])}"
                        }
                    }
                },
            }
        }
        if integration.connect == api::ConnectKind::BrowserProfile {
            BrowserConnectRow { id: integration.id.clone(), name: name.clone(), changed }
        }
    }
}

/// Connect from a browser profile already signed in to the service, beside
/// the fields that take a pasted credential.
#[component]
fn BrowserConnectRow(id: String, name: String, changed: Signal<u64>) -> Element {
    let profiles = hooks::integrations::use_browser_profiles();
    let mut picked = use_signal(String::new);
    let busy = use_signal(|| false);
    let listed = profiles.read().clone().unwrap_or_default();
    let selected = listed
        .iter()
        .find(|profile| profile.id == picked())
        .or(listed.first())
        .map(|profile| profile.id.clone())
        .unwrap_or_default();
    let options: Vec<(String, String)> = listed
        .iter()
        .map(|profile| {
            (
                profile.id.clone(),
                i18n::t_with(
                    "integration_browser_profile",
                    &[
                        ("name", profile.name.clone().into()),
                        ("browser", profile.browser.clone().into()),
                    ],
                ),
            )
        })
        .collect();
    rsx! {
        SettingItem {
            title: i18n::t("integration_browser_title").to_string(),
            control: rsx! {
                if options.is_empty() {
                    p { class: "text-sm text-white/60", "{i18n::t(\"integration_browser_none\")}" }
                } else {
                    div { class: "flex items-center gap-2",
                        AppSelect {
                            class: "settings-select",
                            value: selected.clone(),
                            options,
                            on_change: move |value: String| picked.set(value),
                        }
                        button {
                            class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-2 rounded-xl text-sm transition-colors disabled:opacity-50",
                            disabled: busy(),
                            onclick: move |_| {
                                hooks::integrations::connect_from_browser(
                                    id.clone(),
                                    selected.clone(),
                                    busy,
                                    changed,
                                );
                            },
                            if busy() {
                                "{i18n::t(\"integration_connecting\")}"
                            } else {
                                "{i18n::t_with(\"integration_connect\", &[(\"name\", name.clone().into())])}"
                            }
                        }
                    }
                }
            },
        }
    }
}

#[component]
pub(super) fn DownloadsSection(settings: Signal<Settings>) -> Element {
    let edits = hooks::settings::use_settings();
    rsx! {
        SettingsSection { title: i18n::t("offline_downloads").to_string(),
            SettingItem {
                title: i18n::t("download_quality").to_string(),
                config_key: "offline_quality",
                control: rsx! {
                    AppSelect {
                        class: "settings-select",
                        value: settings.read().library.offline_quality.value_str().to_string(),
                        options: OfflineQuality::ALL
                            .iter()
                            .map(|q| (q.value_str().to_string(), q.label().to_string()))
                            .collect::<Vec<_>>(),
                        on_change: move |value: String| {
                            edits.edit(SettingsEdit::Library(LibraryEdit::OfflineQuality(OfflineQuality::from_value_str(&value))));
                        },
                    }
                }
            }
        }
    }
}

const OFFLINE_CACHE_PRESETS_GB: [u64; 6] = [1, 2, 5, 10, 20, 50];

fn format_bytes(bytes: u64) -> String {
    const GB: u64 = 1_000_000_000;
    const MB: u64 = 1_000_000;
    if bytes >= GB {
        let tenths = (bytes + GB / 20) / (GB / 10);
        if tenths.is_multiple_of(10) {
            format!("{} GB", tenths / 10)
        } else {
            format!("{}.{} GB", tenths / 10, tenths % 10)
        }
    } else {
        format!("{} MB", (bytes + MB / 2) / MB)
    }
}

/// The presets, plus the current size when a settings file set one between them.
fn offline_cache_size_options(current: u64) -> Vec<(String, String)> {
    let mut sizes: Vec<u64> = OFFLINE_CACHE_PRESETS_GB
        .iter()
        .map(|gb| gb * 1_000_000_000)
        .collect();
    if !sizes.contains(&current) {
        sizes.push(current);
        sizes.sort_unstable();
    }
    sizes
        .into_iter()
        .map(|bytes| (bytes.to_string(), format_bytes(bytes)))
        .collect()
}

#[component]
pub(super) fn OfflineCacheSection(settings: Signal<Settings>) -> Element {
    let edits = hooks::settings::use_settings();
    let mut confirming = use_signal(|| false);
    let gens = hooks::db_reactivity::use_generations();
    let mut status = use_resource(move || {
        // The daemon marks the track table changed whenever the cache gains or loses a song.
        let _ = gens.generation(hooks::db_reactivity::Table::Tracks);
        async move {
            hooks::consume_api()
                .offline_cache_status()
                .await
                .inspect_err(
                    |error| tracing::warn!(%error, "reading the offline cache status failed"),
                )
                .ok()
        }
    });
    let enabled = settings.read().library.offline_cache_enabled;
    let max_bytes = settings.read().library.offline_cache_max_bytes;
    let used_bytes = status().flatten().map(|status| status.used_bytes);
    let used_label = used_bytes.map(|used| {
        i18n::t_with(
            "offline_cache_used",
            &[
                ("used", format_bytes(used).into()),
                ("max", format_bytes(max_bytes).into()),
            ],
        )
    });
    let clear = move |_| {
        confirming.set(false);
        spawn(async move {
            if let Err(error) = hooks::consume_api().clear_offline_cache().await {
                tracing::warn!(%error, "clearing the offline cache failed");
                hooks::toast::toast_api_error(&error);
            }
            status.restart();
        });
    };

    rsx! {
        SettingsSection { title: i18n::t("offline_cache").to_string(),
            p { class: "px-5 py-2.5 text-sm text-white/60 text-pretty",
                "{i18n::t(\"offline_cache_description\")}"
            }
            SettingItem {
                title: i18n::t("offline_cache_enabled").to_string(),
                config_key: "offline_cache_enabled",
                control: rsx! {
                    ToggleSetting {
                        enabled,
                        on_change: move |val| edits.edit(SettingsEdit::Library(LibraryEdit::OfflineCacheEnabled(val))),
                    }
                }
            }
            SettingItem {
                title: i18n::t("offline_cache_max_size").to_string(),
                config_key: "offline_cache_max_bytes",
                control: rsx! {
                    AppSelect {
                        class: "settings-select",
                        value: max_bytes.to_string(),
                        options: offline_cache_size_options(max_bytes),
                        on_change: move |value: String| {
                            if let Ok(bytes) = value.parse::<u64>() {
                                edits.edit(SettingsEdit::Library(LibraryEdit::OfflineCacheMaxBytes(bytes)));
                            }
                        },
                    }
                }
            }
            SettingItem {
                title: used_label.clone().unwrap_or_default(),
                control: rsx! {
                    button {
                        class: "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-2 rounded-xl text-sm transition-colors disabled:opacity-50",
                        disabled: used_bytes.is_none_or(|used| used == 0),
                        onclick: move |_| confirming.set(true),
                        "{i18n::t(\"offline_cache_clear\")}"
                    }
                }
            }
        }
        if confirming() {
            components::BackDismiss { on_back: move |_| confirming.set(false) }
            div {
                class: "overlay",
                onclick: move |_| confirming.set(false),
                div {
                    class: "popup",
                    role: "alertdialog",
                    aria_modal: "true",
                    onclick: |evt| evt.stop_propagation(),
                    h2 { "{i18n::t(\"offline_cache_clear\")}" }
                    if let Some(label) = used_label {
                        p { class: "text-sm text-white/60 text-pretty", "{label}" }
                    }
                    div { class: "flex justify-end gap-3 mt-2",
                        button {
                            class: "app-button-outlined px-4 py-2 rounded-lg text-sm font-medium text-slate-400 hover:text-white border border-white/10 hover:bg-white/5 transition-colors active:scale-95 cursor-pointer",
                            onclick: move |_| confirming.set(false),
                            "{i18n::t(\"cancel\")}"
                        }
                        button {
                            class: "app-button-tonal app-button-danger px-4 py-2 rounded-lg text-sm font-medium bg-red-500/20 hover:bg-red-500/30 text-red-300 transition-colors active:scale-95 cursor-pointer",
                            onclick: clear,
                            "{i18n::t(\"offline_cache_clear\")}"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn MetadataSection(settings: Signal<Settings>) -> Element {
    let edits = hooks::settings::use_settings();
    let ctrl = use_context::<PlayerController>();
    let artwork_changed = use_signal(|| 0u64);
    let artwork = hooks::artwork_settings::use_settings(artwork_changed);
    let lyrics_offset = settings.read().lyrics.lyrics_offset_ms;
    let lyrics_offset_auto = settings.read().lyrics.lyrics_offset_auto;
    let lyrics_offset_label = if lyrics_offset_auto {
        format!(
            "{} ms",
            (ctrl.output_latency_secs() * 1000.0).round() as i32
        )
    } else if lyrics_offset == 0 {
        "0 ms".to_string()
    } else {
        format!("{lyrics_offset:+} ms")
    };
    let lyrics_offset_class = if lyrics_offset_auto {
        "settings-slider flex items-center gap-3 min-w-[220px] opacity-40"
    } else {
        "settings-slider flex items-center gap-3 min-w-[220px]"
    };

    rsx! {
        SettingsSection { title: i18n::t("metadata").to_string(),
            components::forms::schema_form::SchemaForm {
                fields: artwork.read().clone().unwrap_or_default(),
                values: Vec::new(),
                on_change: move |value: api::FieldValue| {
                    hooks::artwork_settings::set(value, artwork_changed);
                },
            }
            SettingItem {
                title: i18n::t("prefer_local_lyrics").to_string(),
                config_key: "prefer_local_lyrics",
                control: rsx! {
                    ToggleSetting {
                        enabled: settings.read().lyrics.prefer_local_lyrics,
                        on_change: move |val| edits.edit(SettingsEdit::Lyrics(LyricsEdit::PreferLocalLyrics(val))),
                    }
                }
            }
            SettingItem {
                title: i18n::t("romanize_lyrics").to_string(),
                config_key: "romanize_lyrics",
                control: rsx! {
                    ToggleSetting {
                        enabled: settings.read().lyrics.romanize_lyrics,
                        on_change: move |val| edits.edit(SettingsEdit::Lyrics(LyricsEdit::RomanizeLyrics(val))),
                    }
                }
            }
            SettingItem {
                title: i18n::t("prefer_word_synced_lyrics").to_string(),
                config_key: "prefer_word_synced_lyrics",
                control: rsx! {
                    ToggleSetting {
                        enabled: settings.read().lyrics.prefer_word_synced_lyrics,
                        on_change: move |val| edits.edit(SettingsEdit::Lyrics(LyricsEdit::PreferWordSyncedLyrics(val))),
                    }
                }
            }
            SettingItem {
                title: i18n::t("lyrics_offset_auto").to_string(),
                config_key: "lyrics_offset_auto",
                control: rsx! {
                    ToggleSetting {
                        enabled: lyrics_offset_auto,
                        on_change: move |val| edits.edit(SettingsEdit::Lyrics(LyricsEdit::LyricsOffsetAuto(val))),
                    }
                }
            }
            SettingItem {
                title: i18n::t("lyrics_offset").to_string(),
                config_key: "lyrics_offset_ms",
                control: rsx! {
                    div { class: "{lyrics_offset_class}",
                        input {
                            r#type: "range",
                            min: "{-LYRICS_OFFSET_LIMIT_MS}",
                            max: "{LYRICS_OFFSET_LIMIT_MS}",
                            step: "50",
                            value: "{lyrics_offset}",
                            disabled: lyrics_offset_auto,
                            class: "w-40",
                            style: components::settings::items::range_style(f64::from(lyrics_offset), f64::from(-LYRICS_OFFSET_LIMIT_MS), f64::from(LYRICS_OFFSET_LIMIT_MS)),
                            oninput: move |evt| {
                                if let Some(edit) = lyrics_offset_edit(&evt.value()) {
                                    edits.preview(edit);
                                }
                            },
                            onchange: move |evt| {
                                if let Some(edit) = lyrics_offset_edit(&evt.value()) {
                                    edits.edit(edit);
                                }
                            }
                        }
                        span {
                            class: "text-xs font-mono text-white/80 w-20 text-right",
                            "{lyrics_offset_label}"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn PlayerSection(settings: Signal<Settings>) -> Element {
    let edits = hooks::settings::use_settings();
    let ctrl = use_context::<PlayerController>();
    let caps = hooks::sources::use_capabilities();
    let caps = caps.read().clone();
    let output_devices = use_resource(|| async move {
        hooks::consume_api()
            .output_devices()
            .await
            .inspect_err(|error| tracing::warn!(%error, "listing output devices failed"))
            .unwrap_or_default()
    });
    let crossfade_label = if settings.read().playback.crossfade_seconds == 0 {
        i18n::t("crossfade_off")
    } else {
        format!("{}s", settings.read().playback.crossfade_seconds)
    };

    rsx! {
        SettingsSection { title: i18n::t("player_settings").to_string(),
            SettingsGroup { label: i18n::t("settings_group_playback") }
            SettingItem {
                title: i18n::t("crossfade").to_string(),
                config_key: "crossfade_seconds",
                control: rsx! {
                    div { class: "settings-slider flex items-center gap-3 min-w-[220px]",
                        input {
                            r#type: "range",
                            min: "0",
                            max: "12",
                            step: "1",
                            value: format!("{}", settings.read().playback.crossfade_seconds),
                            class: "w-40",
                            style: components::settings::items::range_style(f64::from(settings.read().playback.crossfade_seconds), 0.0, 12.0),
                            oninput: move |evt| {
                                if let Some(edit) = crossfade_edit(&evt.value()) {
                                    edits.preview(edit);
                                }
                            },
                            onchange: move |evt| {
                                if let Some(edit) = crossfade_edit(&evt.value()) {
                                    edits.edit(edit);
                                }
                            }
                        }
                        span {
                            class: "text-xs font-mono text-white/80 w-16 text-right",
                            "{crossfade_label}"
                        }
                    }
                }
            }
            if !cfg!(target_os = "android") {
                SettingItem {
                    title: i18n::t("volume_scroll_step").to_string(),
                    config_key: "volume_scroll_step",
                    control: rsx! {
                        div { class: "settings-slider flex items-center gap-3 min-w-[220px]",
                            input {
                                r#type: "range",
                                min: "1",
                                max: "50",
                                step: "1",
                                value: format!("{}", (settings.read().playback.volume_scroll_step * 100.0).round() as i32),
                                class: "w-40",
                                style: components::settings::items::range_style(f64::from(settings.read().playback.volume_scroll_step) * 100.0, 1.0, 50.0),
                                oninput: move |evt| {
                                    if let Some(edit) = volume_scroll_step_edit(&evt.value()) {
                                        edits.preview(edit);
                                    }
                                },
                                onchange: move |evt| {
                                    if let Some(edit) = volume_scroll_step_edit(&evt.value()) {
                                        edits.edit(edit);
                                    }
                                }
                            }
                            span {
                                class: "text-xs font-mono text-white/80 w-16 text-right",
                                "{(settings.read().playback.volume_scroll_step * 100.0).round() as i32}%"
                            }
                        }
                    }
                }
            }
            // Shown for every source: a radio plugin can go on where the source has no radio.
            SettingItem {
                title: i18n::t("autoplay_radio").to_string(),
                config_key: "autoplay_radio",
                control: rsx! {
                    ToggleSetting {
                        enabled: settings.read().playback.autoplay_radio,
                        on_change: move |val| edits.edit(SettingsEdit::Playback(PlaybackEdit::AutoplayRadio(val))),
                    }
                }
            }
            if caps.explicit_flags {
                SettingItem {
                    title: i18n::t("skip_explicit").to_string(),
                    config_key: "skip_explicit",
                    control: rsx! {
                        ToggleSetting {
                            enabled: settings.read().playback.skip_explicit,
                            on_change: move |val| edits.edit(SettingsEdit::Playback(PlaybackEdit::SkipExplicit(val))),
                        }
                    }
                }
            }
            if caps.stream_quality || caps.watch_history {
                SettingsGroup { label: i18n::t("settings_group_streaming") }
            }
            if caps.stream_quality {
                SettingItem {
                    title: i18n::t("stream_quality").to_string(),
                    config_key: "stream_quality",
                    control: rsx! {
                        StreamQualitySelector {
                            current: settings.read().playback.stream_quality,
                            on_change: move |quality| edits.edit(SettingsEdit::Playback(PlaybackEdit::StreamQuality(quality))),
                        }
                    }
                }
            }
            if caps.watch_history {
                SettingItem {
                    title: i18n::t("pause_watch_history").to_string(),
                    config_key: "pause_watch_history",
                    control: rsx! {
                        ToggleSetting {
                            enabled: settings.read().playback.pause_watch_history,
                            on_change: move |val| edits.edit(SettingsEdit::Playback(PlaybackEdit::PauseWatchHistory(val))),
                        }
                    }
                }
            }
            SettingsGroup { label: i18n::t("settings_group_output") }
            SettingItem {
                title: i18n::t("channel_mode").to_string(),
                config_key: "channel_mode",
                control: rsx! {
                    ChannelModeSelector {
                        current: settings.read().playback.channel_mode,
                        on_change: move |mode| {
                            edits.edit(SettingsEdit::Playback(PlaybackEdit::ChannelMode(mode)));
                        }
                    }
                }
            }
            SettingItem {
                title: i18n::t("device_change_behavior").to_string(),
                config_key: "device_change_behavior",
                control: rsx! {
                    DeviceChangeBehaviorSelector {
                        current: settings.read().playback.device_change_behavior,
                        on_change: move |behavior| {
                            edits.edit(SettingsEdit::Playback(PlaybackEdit::DeviceChangeBehavior(behavior)));
                        }
                    }
                }
            }
            SettingItem {
                title: i18n::t("output_device").to_string(),
                config_key: "output_device",
                control: rsx! {
                    AppSelect {
                        value: settings.read().playback.output_device.clone().unwrap_or_default(),
                        options: output_device_options(
                            &output_devices().unwrap_or_default(),
                            settings.read().playback.output_device.as_deref(),
                        ),
                        on_change: move |id: String| {
                            let device = (!id.is_empty()).then_some(id);
                            edits.edit(SettingsEdit::Playback(PlaybackEdit::OutputDevice(device)));
                        },
                        class: "settings-select",
                    }
                }
            }
            if offers_exclusive(
                &output_devices().unwrap_or_default(),
                &settings.read().playback,
            ) {
                SettingItem {
                    title: i18n::t("exclusive_output").to_string(),
                    config_key: "exclusive_output",
                    nested: true,
                    control: rsx! {
                        ToggleSetting {
                            enabled: settings.read().playback.exclusive_output,
                            on_change: move |on| edits.edit(SettingsEdit::Playback(PlaybackEdit::ExclusiveOutput(on))),
                        }
                    }
                }
            }
            SettingItem {
                title: i18n::t("sample_rate_mode").to_string(),
                config_key: "sample_rate_mode",
                control: rsx! {
                    SampleRateModeSelector {
                        current: settings.read().playback.sample_rate_mode,
                        on_change: move |mode| {
                            edits.edit(SettingsEdit::Playback(PlaybackEdit::SampleRateMode(mode)));
                        }
                    }
                }
            }
            SettingsGroup { label: i18n::t("settings_group_loudness") }
            SettingItem {
                title: i18n::t("replay_gain").to_string(),
                config_key: "replay_gain",
                control: rsx! {
                    ReplayGainModeSelector {
                        current: settings.read().playback.replay_gain.mode,
                        on_change: move |mode| {
                            let mut replay_gain = settings.peek().playback.replay_gain;
                            replay_gain.mode = mode;
                            edits.edit(SettingsEdit::Playback(PlaybackEdit::ReplayGain(replay_gain)));
                        }
                    }
                }
            }
            SettingItem {
                title: i18n::t("replay_gain_youtube_loudness").to_string(),
                config_key: "replay_gain",
                control: rsx! {
                    ToggleSetting {
                        enabled: settings.read().playback.replay_gain.normalize_loudness,
                        on_change: move |enabled| {
                            let mut replay_gain = settings.peek().playback.replay_gain;
                            replay_gain.normalize_loudness = enabled;
                            edits.edit(SettingsEdit::Playback(PlaybackEdit::ReplayGain(replay_gain)));
                        }
                    }
                }
            }
            if settings.read().playback.replay_gain.mode != ReplayGainMode::Off {
                SettingItem {
                    title: i18n::t("replay_gain_prevent_clipping").to_string(),
                    config_key: "replay_gain",
                    nested: true,
                    control: rsx! {
                        ToggleSetting {
                            enabled: settings.read().playback.replay_gain.prevent_clipping,
                            on_change: move |enabled| {
                                let mut replay_gain = settings.peek().playback.replay_gain;
                                replay_gain.prevent_clipping = enabled;
                                edits.edit(SettingsEdit::Playback(PlaybackEdit::ReplayGain(replay_gain)));
                            }
                        }
                    }
                }
                SettingItem {
                    title: i18n::t("replay_gain_preamp").to_string(),
                    config_key: "replay_gain",
                    nested: true,
                    control: rsx! {
                        GainSlider {
                            value: settings.read().playback.replay_gain.preamp_db,
                            min: -15.0,
                            max: 15.0,
                            on_preview: move |db| {
                                let mut replay_gain = settings.peek().playback.replay_gain;
                                replay_gain.preamp_db = db;
                                edits.preview(SettingsEdit::Playback(PlaybackEdit::ReplayGain(replay_gain)));
                                ctrl.preview_replay_gain(replay_gain);
                            },
                            on_commit: move |db| {
                                let mut replay_gain = settings.peek().playback.replay_gain;
                                replay_gain.preamp_db = db;
                                edits.edit(SettingsEdit::Playback(PlaybackEdit::ReplayGain(replay_gain)));
                            }
                        }
                    }
                }
                SettingItem {
                    title: i18n::t("replay_gain_fallback").to_string(),
                    config_key: "replay_gain",
                    nested: true,
                    control: rsx! {
                        GainSlider {
                            value: settings.read().playback.replay_gain.fallback_gain_db,
                            min: -15.0,
                            max: 15.0,
                            on_preview: move |db| {
                                let mut replay_gain = settings.peek().playback.replay_gain;
                                replay_gain.fallback_gain_db = db;
                                edits.preview(SettingsEdit::Playback(PlaybackEdit::ReplayGain(replay_gain)));
                                ctrl.preview_replay_gain(replay_gain);
                            },
                            on_commit: move |db| {
                                let mut replay_gain = settings.peek().playback.replay_gain;
                                replay_gain.fallback_gain_db = db;
                                edits.edit(SettingsEdit::Playback(PlaybackEdit::ReplayGain(replay_gain)));
                            }
                        }
                    }
                }
            }
            if !cfg!(target_os = "android") {
                EqualizerItem { settings }
            }
        }
    }
}

#[component]
pub(super) fn EqualizerSection(settings: Signal<Settings>) -> Element {
    rsx! {
        SettingsSection { title: i18n::t("equalizer").to_string(),
            EqualizerItem { settings }
        }
    }
}

#[component]
fn EqualizerItem(settings: Signal<Settings>) -> Element {
    let edits = hooks::settings::use_settings();
    let ctrl = use_context::<PlayerController>();
    rsx! {
        SettingItem {
            title: i18n::t("equalizer").to_string(),
            config_key: "equalizer",
            stacked: true,
            control: rsx! {
                EqualizerPanel {
                    current: settings.read().playback.equalizer.clone(),
                    on_preview: move |equalizer: config::EqualizerSettings| {
                        ctrl.preview_equalizer(equalizer);
                    },
                    on_commit: move |equalizer: config::EqualizerSettings| {
                        edits.edit(SettingsEdit::Playback(PlaybackEdit::Equalizer(equalizer)));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_in_decimal_units() {
        assert_eq!(format_bytes(0), "0 MB");
        assert_eq!(format_bytes(500_000_000), "500 MB");
        assert_eq!(format_bytes(5_000_000_000), "5 GB");
        assert_eq!(format_bytes(1_234_000_000), "1.2 GB");
        assert_eq!(format_bytes(1_000_000_000_000), "1000 GB");
    }

    #[test]
    fn a_size_between_the_presets_is_offered_in_order() {
        let options = offline_cache_size_options(3_000_000_000);
        let values: Vec<&str> = options.iter().map(|(value, _)| value.as_str()).collect();
        assert_eq!(
            values,
            [
                "1000000000",
                "2000000000",
                "3000000000",
                "5000000000",
                "10000000000",
                "20000000000",
                "50000000000"
            ]
        );
        assert_eq!(offline_cache_size_options(5_000_000_000).len(), 6);
    }
}

#[component]
pub(super) fn PluginsSection() -> Element {
    let changed = use_signal(|| 0u64);
    let busy = use_signal(|| Option::<String>::None);
    let catalog = hooks::plugins::use_plugins(changed);
    let catalog = catalog().flatten().unwrap_or_default();
    let unreachable = catalog.marketplace_error.map(|error| {
        i18n::t_with(
            "plugins_marketplace_unreachable",
            &[("error", error.into())],
        )
    });
    let (installed, available): (Vec<_>, Vec<_>) = catalog.plugins.into_iter().partition(on_disk);

    rsx! {
        SettingsSection { title: i18n::t("plugins").to_string(),
            p { class: "px-5 py-2.5 text-sm text-white/60 text-pretty",
                "{i18n::t(\"plugins_description\")}"
            }
            SettingsGroup { label: i18n::t("plugins_installed") }
            for plugin in installed {
                PluginRow { key: "{plugin.id}", plugin, busy, changed }
            }
            SettingsGroup { label: i18n::t("plugins_marketplace") }
            if let Some(unreachable) = unreachable {
                p { class: "px-5 py-2.5 text-sm text-amber-300/80 text-pretty", "{unreachable}" }
            } else if available.is_empty() {
                p { class: "px-5 py-2.5 text-sm text-white/50", "{i18n::t(\"plugins_marketplace_empty\")}" }
            }
            for plugin in available {
                PluginRow { key: "{plugin.id}", plugin, busy, changed }
            }
        }
    }
}

/// An update is only ever a build in the plugin directory or a newer listing
/// of an installed plugin, so a plugin with one is on disk even when an
/// update that waited across a restart left nothing of it loaded.
fn on_disk(plugin: &api::PluginInfo) -> bool {
    plugin.installed_version.is_some() || plugin.update.is_some()
}

#[component]
fn PluginRow(
    plugin: api::PluginInfo,
    busy: Signal<Option<String>>,
    changed: Signal<u64>,
) -> Element {
    let super::OpenCategory(mut open) = use_context();
    // Its fields live under Connectivity, which this is the way to.
    let set_up = plugin.integration && plugin.installed_version.is_some();
    let community = plugin.origin == api::PluginOrigin::Community;
    let working = busy().is_some_and(|id| id == plugin.id);
    let idle = busy().is_none();
    let version = plugin
        .installed_version
        .clone()
        .or_else(|| plugin.available_version.clone())
        .unwrap_or_default();
    let origin = if community {
        i18n::t("plugin_community")
    } else {
        i18n::t("plugin_official")
    };
    let shown = |network: &[String]| -> String {
        network
            .iter()
            .map(|host| match host.as_str() {
                "$server" => i18n::t("plugin_your_server"),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let reaches = (!plugin.network.is_empty()).then(|| {
        i18n::t_with(
            "plugin_reaches",
            &[("hosts", shown(&plugin.network).into())],
        )
    });
    let update_reaches = plugin
        .update
        .as_ref()
        .map(api::PluginUpdate::new_hosts)
        .filter(|added| !added.is_empty())
        .map(|added| i18n::t_with("plugin_update_reaches", &[("hosts", shown(&added).into())]));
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
    let consent = plugin.consent();
    let update = plugin.update.clone();
    // A package manager's plugin is its own to remove.
    let removable = community && !plugin.system && on_disk(&plugin);
    let byline = (!plugin.author.is_empty())
        .then(|| i18n::t_with("plugin_by", &[("author", plugin.author.clone().into())]));
    let install_id = plugin.id.clone();
    let remove_id = plugin.id.clone();
    let button = "app-button-tonal bg-white/10 hover:bg-white/20 text-white px-3 py-2 rounded-xl text-sm transition-colors disabled:opacity-50";

    rsx! {
        div { class: "settings-row flex items-start justify-between gap-5 px-5 py-3",
            div { class: "min-w-0 flex flex-col gap-1",
                div { class: "flex items-center gap-2 flex-wrap",
                    p { class: "text-sm text-white/90 font-medium", "{plugin.name}" }
                    span { class: "text-[10px] uppercase tracking-wide px-1.5 py-0.5 rounded bg-white/10 text-white/60", "{origin}" }
                    if plugin.system {
                        span { class: "text-[10px] uppercase tracking-wide px-1.5 py-0.5 rounded bg-white/10 text-white/60", "{i18n::t(\"plugin_system\")}" }
                    }
                    if !plugin.sandboxed {
                        span { class: "text-[10px] uppercase tracking-wide px-1.5 py-0.5 rounded bg-white/10 text-white/60", "{i18n::t(\"plugin_native\")}" }
                    }
                    if plugin.integration {
                        span { class: "text-[10px] uppercase tracking-wide px-1.5 py-0.5 rounded bg-white/10 text-white/60", "{i18n::t(\"plugin_integration\")}" }
                    }
                    span { class: "text-xs text-white/40", "{version}" }
                }
                if let Some(byline) = byline {
                    p { class: "text-xs text-white/50", "{byline}" }
                }
                if !plugin.description.is_empty() {
                    p { class: "text-xs text-white/60 text-pretty", "{plugin.description}" }
                }
                if let Some(reaches) = reaches {
                    p { class: "text-xs text-white/40 break-all",
                        i { class: "fa-solid fa-globe mr-1" }
                        "{reaches}"
                    }
                }
                if plugin.integration {
                    p { class: "text-xs text-white/60", "{i18n::t(\"plugin_integration_hint\")}" }
                }
                if reads_library {
                    p { class: "text-xs text-white/60",
                        i { class: "fa-solid fa-triangle-exclamation mr-1" }
                        "{i18n::t(\"plugin_reads_library\")}"
                    }
                }
                if reads_audio {
                    p { class: "text-xs text-white/60",
                        i { class: "fa-solid fa-triangle-exclamation mr-1" }
                        "{i18n::t(\"plugin_reads_audio\")}"
                    }
                }
                if keeps_storage {
                    p { class: "text-xs text-white/60",
                        i { class: "fa-solid fa-triangle-exclamation mr-1" }
                        "{i18n::t(\"plugin_keeps_storage\")}"
                    }
                }
                if controls_playback {
                    p { class: "text-xs text-white/60",
                        i { class: "fa-solid fa-triangle-exclamation mr-1" }
                        "{i18n::t(\"plugin_controls_playback\")}"
                    }
                }
                if plugin.reads_folders {
                    p { class: "text-xs text-white/60",
                        i { class: "fa-solid fa-triangle-exclamation mr-1" }
                        "{i18n::t(\"plugin_reads_folders\")}"
                    }
                }
                if let Some(update_reaches) = update_reaches {
                    p { class: "text-xs text-white/60 break-all",
                        i { class: "fa-solid fa-triangle-exclamation mr-1" }
                        "{update_reaches}"
                    }
                }
            }
            if set_up {
                button {
                    class: "{button} shrink-0",
                    onclick: move |_| open.set(super::navigation::SettingsCategory::Connectivity),
                    "{i18n::t(\"plugin_set_up\")}"
                }
            }
            // An update waiting for its hosts can replace an official plugin
            // too, so it is approved whatever the origin; only removal is
            // limited to community plugins.
            if community || update.is_some() {
                div { class: "flex items-center gap-2 shrink-0",
                    if working {
                        span { class: "text-sm text-white/60", "{i18n::t(\"plugin_working\")}" }
                    } else if update.is_some() {
                        button {
                            class: "{button}",
                            disabled: !idle,
                            onclick: move |_| hooks::plugins::install(
                                install_id.clone(),
                                consent.clone(),
                                busy,
                                changed,
                            ),
                            "{i18n::t(\"plugin_update\")}"
                        }
                        if removable {
                            button {
                                class: "{button}",
                                disabled: !idle,
                                onclick: move |_| hooks::plugins::uninstall(remove_id.clone(), busy, changed),
                                "{i18n::t(\"plugin_remove\")}"
                            }
                        }
                    } else if plugin.installed_version.is_none() {
                        button {
                            class: "{button}",
                            disabled: !idle,
                            onclick: move |_| hooks::plugins::install(
                                install_id.clone(),
                                consent.clone(),
                                busy,
                                changed,
                            ),
                            "{i18n::t(\"plugin_install\")}"
                        }
                    } else if removable {
                        button {
                            class: "{button}",
                            disabled: !idle,
                            onclick: move |_| hooks::plugins::uninstall(remove_id.clone(), busy, changed),
                            "{i18n::t(\"plugin_remove\")}"
                        }
                    }
                }
            }
        }
    }
}
