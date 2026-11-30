//! Kopuzer hub wire conversions: `api::Hub*` <-> `proto::Hub*`.

use crate::*;

pub fn hub_oauth_provider_to_proto(value: api::HubOauthProvider) -> HubOauthProvider {
    match value {
        api::HubOauthProvider::Google => HubOauthProvider::Google,
        api::HubOauthProvider::Apple => HubOauthProvider::Apple,
        api::HubOauthProvider::Facebook => HubOauthProvider::Facebook,
    }
}

pub fn hub_oauth_provider_from_proto(value: i32) -> Option<api::HubOauthProvider> {
    match HubOauthProvider::try_from(value).ok()? {
        HubOauthProvider::Google => Some(api::HubOauthProvider::Google),
        HubOauthProvider::Apple => Some(api::HubOauthProvider::Apple),
        HubOauthProvider::Facebook => Some(api::HubOauthProvider::Facebook),
        HubOauthProvider::Unspecified => None,
    }
}

pub fn hub_linked_identity_to_proto(value: &api::HubLinkedIdentity) -> HubLinkedIdentity {
    HubLinkedIdentity {
        provider: hub_oauth_provider_to_proto(value.provider) as i32,
        email: value.email.clone(),
        email_verified: value.email_verified,
        linked_at_unix: value.linked_at_unix,
    }
}

pub fn hub_linked_identity_from_proto(value: &HubLinkedIdentity) -> Option<api::HubLinkedIdentity> {
    Some(api::HubLinkedIdentity {
        provider: hub_oauth_provider_from_proto(value.provider)?,
        email: value.email.clone(),
        email_verified: value.email_verified,
        linked_at_unix: value.linked_at_unix,
    })
}

pub fn hub_user_profile_to_proto(value: &api::HubUserProfile) -> HubUserProfile {
    HubUserProfile {
        user_id: value.user_id.clone(),
        email: value.email.clone(),
        email_verified: value.email_verified,
        display_name: value.display_name.clone(),
        avatar_url: value.avatar_url.clone(),
        has_password: value.has_password,
        linked_identities: value
            .linked_identities
            .iter()
            .map(hub_linked_identity_to_proto)
            .collect(),
        created_at_unix: value.created_at_unix,
    }
}

pub fn hub_user_profile_from_proto(value: &HubUserProfile) -> api::HubUserProfile {
    api::HubUserProfile {
        user_id: value.user_id.clone(),
        email: value.email.clone(),
        email_verified: value.email_verified,
        display_name: value.display_name.clone(),
        avatar_url: value.avatar_url.clone(),
        has_password: value.has_password,
        linked_identities: value
            .linked_identities
            .iter()
            .filter_map(hub_linked_identity_from_proto)
            .collect(),
        created_at_unix: value.created_at_unix,
    }
}

pub fn hub_device_info_to_proto(value: &api::HubDeviceInfo) -> HubDeviceInfo {
    HubDeviceInfo {
        device_id: value.device_id.clone(),
        name: value.name.clone(),
        platform: value.platform.clone(),
        created_at_unix: value.created_at_unix,
        last_seen_at_unix: value.last_seen_at_unix,
        is_current: value.is_current,
    }
}

pub fn hub_device_info_from_proto(value: &HubDeviceInfo) -> api::HubDeviceInfo {
    api::HubDeviceInfo {
        device_id: value.device_id.clone(),
        name: value.name.clone(),
        platform: value.platform.clone(),
        created_at_unix: value.created_at_unix,
        last_seen_at_unix: value.last_seen_at_unix,
        is_current: value.is_current,
    }
}

pub fn hub_passkey_info_to_proto(value: &api::HubPasskeyInfo) -> HubPasskeyInfo {
    HubPasskeyInfo {
        id: value.id.clone(),
        name: value.name.clone(),
        created_at_unix: value.created_at_unix,
        last_used_at_unix: value.last_used_at_unix,
    }
}

pub fn hub_passkey_info_from_proto(value: &HubPasskeyInfo) -> api::HubPasskeyInfo {
    api::HubPasskeyInfo {
        id: value.id.clone(),
        name: value.name.clone(),
        created_at_unix: value.created_at_unix,
        last_used_at_unix: value.last_used_at_unix,
    }
}

pub fn hub_passkey_challenge_to_proto(value: &api::HubPasskeyChallenge) -> HubPasskeyChallenge {
    HubPasskeyChallenge {
        challenge_id: value.challenge_id.clone(),
        options_json: value.options_json.clone(),
    }
}

pub fn hub_passkey_challenge_from_proto(value: &HubPasskeyChallenge) -> api::HubPasskeyChallenge {
    api::HubPasskeyChallenge {
        challenge_id: value.challenge_id.clone(),
        options_json: value.options_json.clone(),
    }
}

pub fn hub_oauth_start_to_proto(value: &api::HubOauthStart) -> HubOauthStart {
    HubOauthStart {
        authorization_url: value.authorization_url.clone(),
        state: value.state.clone(),
    }
}

pub fn hub_oauth_start_from_proto(value: &HubOauthStart) -> api::HubOauthStart {
    api::HubOauthStart {
        authorization_url: value.authorization_url.clone(),
        state: value.state.clone(),
    }
}

pub fn hub_oauth_complete_to_proto(
    value: &api::HubOauthCompleteRequest,
) -> HubCompleteOauthRequest {
    HubCompleteOauthRequest {
        provider: hub_oauth_provider_to_proto(value.provider) as i32,
        code: value.code.clone(),
        redirect_uri: value.redirect_uri.clone(),
        state: value.state.clone(),
        code_verifier: value.code_verifier.clone(),
        id_token: value.id_token.clone(),
        access_token: value.access_token.clone(),
        display_name_hint: value.display_name_hint.clone(),
    }
}

pub fn hub_oauth_complete_from_proto(
    value: &HubCompleteOauthRequest,
) -> Option<api::HubOauthCompleteRequest> {
    Some(api::HubOauthCompleteRequest {
        provider: hub_oauth_provider_from_proto(value.provider)?,
        code: value.code.clone(),
        redirect_uri: value.redirect_uri.clone(),
        state: value.state.clone(),
        code_verifier: value.code_verifier.clone(),
        id_token: value.id_token.clone(),
        access_token: value.access_token.clone(),
        display_name_hint: value.display_name_hint.clone(),
    })
}

pub fn hub_auth_result_to_proto(value: &api::HubAuthResult) -> HubAuthResult {
    HubAuthResult {
        user: Some(hub_user_profile_to_proto(&value.user)),
        device: Some(hub_device_info_to_proto(&value.device)),
        linked_existing_account: value.linked_existing_account,
    }
}

pub fn hub_auth_result_from_proto(value: &HubAuthResult) -> api::HubAuthResult {
    api::HubAuthResult {
        user: value
            .user
            .as_ref()
            .map(hub_user_profile_from_proto)
            .unwrap_or_default(),
        device: value
            .device
            .as_ref()
            .map(hub_device_info_from_proto)
            .unwrap_or_default(),
        linked_existing_account: value.linked_existing_account,
    }
}

pub fn hub_status_to_proto(value: &api::HubStatus) -> HubStatus {
    HubStatus {
        signed_in: value.signed_in,
        hub_url: value.hub_url.clone(),
        device_id: value.device_id.clone(),
        user: value.user.as_ref().map(hub_user_profile_to_proto),
    }
}

pub fn hub_status_from_proto(value: &HubStatus) -> api::HubStatus {
    api::HubStatus {
        signed_in: value.signed_in,
        hub_url: value.hub_url.clone(),
        device_id: value.device_id.clone(),
        user: value.user.as_ref().map(hub_user_profile_from_proto),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_types_survive_the_wire_round_trip() {
        let user = api::HubUserProfile {
            user_id: "u1".into(),
            email: "alice@example.com".into(),
            email_verified: true,
            display_name: "Alice".into(),
            avatar_url: "https://example.com/a.png".into(),
            has_password: true,
            linked_identities: vec![
                api::HubLinkedIdentity {
                    provider: api::HubOauthProvider::Google,
                    email: "alice@example.com".into(),
                    email_verified: true,
                    linked_at_unix: 100,
                },
                api::HubLinkedIdentity {
                    provider: api::HubOauthProvider::Apple,
                    email: "alice@example.com".into(),
                    email_verified: true,
                    linked_at_unix: 200,
                },
                api::HubLinkedIdentity {
                    provider: api::HubOauthProvider::Facebook,
                    email: "alice@example.com".into(),
                    email_verified: false,
                    linked_at_unix: 300,
                },
            ],
            created_at_unix: 50,
        };
        let device = api::HubDeviceInfo {
            device_id: "d1".into(),
            name: "workstation".into(),
            platform: "linux".into(),
            created_at_unix: 60,
            last_seen_at_unix: 70,
            is_current: true,
        };
        let status = api::HubStatus {
            signed_in: true,
            hub_url: "https://kopuz.moe".into(),
            device_id: "d1".into(),
            user: Some(user.clone()),
        };
        assert_eq!(hub_status_from_proto(&hub_status_to_proto(&status)), status);

        let auth = api::HubAuthResult {
            user,
            device,
            linked_existing_account: true,
        };
        assert_eq!(
            hub_auth_result_from_proto(&hub_auth_result_to_proto(&auth)),
            auth
        );

        let passkey = api::HubPasskeyInfo {
            id: "pk1".into(),
            name: "YubiKey".into(),
            created_at_unix: 10,
            last_used_at_unix: 20,
        };
        assert_eq!(
            hub_passkey_info_from_proto(&hub_passkey_info_to_proto(&passkey)),
            passkey
        );

        let challenge = api::HubPasskeyChallenge {
            challenge_id: "c1".into(),
            options_json: r#"{"publicKey":{}}"#.into(),
        };
        assert_eq!(
            hub_passkey_challenge_from_proto(&hub_passkey_challenge_to_proto(&challenge)),
            challenge
        );

        let complete = api::HubOauthCompleteRequest {
            provider: api::HubOauthProvider::Google,
            code: "abc".into(),
            redirect_uri: "http://127.0.0.1:9999/callback".into(),
            state: "st".into(),
            code_verifier: "ver".into(),
            id_token: String::new(),
            access_token: String::new(),
            display_name_hint: "Alice".into(),
        };
        assert_eq!(
            hub_oauth_complete_from_proto(&hub_oauth_complete_to_proto(&complete)),
            Some(complete)
        );
    }
}
