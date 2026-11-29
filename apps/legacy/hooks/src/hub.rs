//! Kopuz Account (Kopuzer hub) hooks for the legacy Dioxus frontend.

use dioxus::prelude::*;

use crate::api::{consume_api, use_api};
use crate::db_reactivity::{Table, use_generations};
use crate::toast::{toast, toast_api_error};

pub fn use_hub_status() -> Resource<api::HubStatus> {
    let api = use_api();
    let gens = use_generations();
    use_resource(move || {
        let _ = gens.generation(Table::Hub);
        let api = api.clone();
        async move { api.hub_status().await.unwrap_or_default() }
    })
}

pub fn use_hub_devices(signed_in: bool) -> Resource<Vec<api::HubDeviceInfo>> {
    let api = use_api();
    let gens = use_generations();
    use_resource(move || {
        let _ = gens.generation(Table::Hub);
        let api = api.clone();
        async move {
            if !signed_in {
                return Vec::new();
            }
            api.hub_list_devices().await.unwrap_or_default()
        }
    })
}

pub fn use_hub_passkeys(signed_in: bool) -> Resource<Vec<api::HubPasskeyInfo>> {
    let api = use_api();
    let gens = use_generations();
    use_resource(move || {
        let _ = gens.generation(Table::Hub);
        let api = api.clone();
        async move {
            if !signed_in {
                return Vec::new();
            }
            api.hub_list_passkeys().await.unwrap_or_default()
        }
    })
}

pub fn login_password(
    email: String,
    password: String,
    mut busy: Signal<bool>,
    mut done: Signal<u64>,
) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api.hub_login(email, password).await {
            Ok(_) => done += 1,
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

pub fn register_password(
    email: String,
    password: String,
    display_name: String,
    mut busy: Signal<bool>,
    mut done: Signal<u64>,
) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api.hub_register(email, password, display_name).await {
            Ok(_) => done += 1,
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

pub fn login_oauth(
    provider: api::HubOauthProvider,
    linked_message: String,
    mut busy: Signal<bool>,
    mut done: Signal<u64>,
) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api.hub_oauth_login(provider).await {
            Ok(auth) => {
                if auth.linked_existing_account {
                    toast(&linked_message);
                }
                done += 1;
            }
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

pub fn logout(mut busy: Signal<bool>, mut done: Signal<u64>) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api.hub_logout().await {
            Ok(()) => done += 1,
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

pub fn revoke_device(device_id: String, mut done: Signal<u64>) {
    let api = consume_api();
    spawn(async move {
        match api.hub_revoke_device(device_id).await {
            Ok(()) => done += 1,
            Err(error) => toast_api_error(&error),
        }
    });
}

pub fn delete_passkey(passkey_id: String, mut done: Signal<u64>) {
    let api = consume_api();
    spawn(async move {
        match api.hub_delete_passkey(passkey_id).await {
            Ok(()) => done += 1,
            Err(error) => toast_api_error(&error),
        }
    });
}
