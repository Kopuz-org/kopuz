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

pub fn use_jam_status() -> Resource<api::JamStatus> {
    let api = use_api();
    let gens = use_generations();
    use_resource(move || {
        let _ = gens.generation(Table::Hub);
        let api = api.clone();
        async move { api.jam_status().await.unwrap_or_default() }
    })
}

pub fn jam_create(mut busy: Signal<bool>, mut done: Signal<u64>) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api
            .jam_create(
                String::new(),
                api::JamControlPolicy::HostTransportSharedQueue,
                true,
            )
            .await
        {
            Ok(_) => done += 1,
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

pub fn jam_join(invite_code: String, mut busy: Signal<bool>, mut done: Signal<u64>) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api.jam_join(invite_code).await {
            Ok(_) => done += 1,
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

pub fn jam_leave(mut done: Signal<u64>) {
    let api = consume_api();
    spawn(async move {
        match api.jam_leave().await {
            Ok(()) => done += 1,
            Err(error) => toast_api_error(&error),
        }
    });
}

pub fn jam_enqueue_track(key: String, mut done: Signal<u64>) {
    let api = consume_api();
    spawn(async move {
        match api.jam_enqueue(vec![key], false).await {
            Ok(()) => done += 1,
            Err(error) => toast_api_error(&error),
        }
    });
}

pub fn use_hub_sync_status() -> Resource<api::HubSyncStatus> {
    let api = use_api();
    let gens = use_generations();
    use_resource(move || {
        let _ = gens.generation(Table::Hub);
        let api = api.clone();
        async move { api.hub_sync_status().await.unwrap_or_default() }
    })
}

pub fn sync_now(mut busy: Signal<bool>, mut done: Signal<u64>) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api.hub_sync_now().await {
            Ok(_) => done += 1,
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

pub fn use_hub_account_key() -> Resource<api::HubAccountKeyStatus> {
    let api = use_api();
    let gens = use_generations();
    use_resource(move || {
        let _ = gens.generation(Table::Hub);
        let api = api.clone();
        async move { api.hub_account_key_status().await.unwrap_or_default() }
    })
}

pub fn create_account_key(mut busy: Signal<bool>, mut done: Signal<u64>) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api.hub_create_account_key().await {
            Ok(_) => done += 1,
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

pub fn import_account_key(code: String, mut busy: Signal<bool>, mut done: Signal<u64>) {
    let api = consume_api();
    busy.set(true);
    spawn(async move {
        match api.hub_import_account_key(code).await {
            Ok(_) => done += 1,
            Err(error) => toast_api_error(&error),
        }
        busy.set(false);
    });
}

/// Fills `code` with the recovery code, or clears it when it is already shown.
pub fn toggle_recovery_code(mut code: Signal<Option<String>>) {
    if code.read().is_some() {
        code.set(None);
        return;
    }
    let api = consume_api();
    spawn(async move {
        match api.hub_export_account_key().await {
            Ok(value) => code.set(Some(value)),
            Err(error) => toast_api_error(&error),
        }
    });
}
