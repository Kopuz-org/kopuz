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

pub fn jam_policy_to_proto(v: api::JamControlPolicy) -> JamControlPolicy {
    match v {
        api::JamControlPolicy::HostTransportSharedQueue => {
            JamControlPolicy::HostTransportSharedQueue
        }
        api::JamControlPolicy::Everyone => JamControlPolicy::Everyone,
        api::JamControlPolicy::HostOnly => JamControlPolicy::HostOnly,
    }
}

pub fn jam_policy_from_proto(v: i32) -> api::JamControlPolicy {
    match JamControlPolicy::try_from(v).unwrap_or(JamControlPolicy::Unspecified) {
        JamControlPolicy::Everyone => api::JamControlPolicy::Everyone,
        JamControlPolicy::HostOnly => api::JamControlPolicy::HostOnly,
        JamControlPolicy::HostTransportSharedQueue | JamControlPolicy::Unspecified => {
            api::JamControlPolicy::HostTransportSharedQueue
        }
    }
}

pub fn jam_track_to_proto(v: &api::JamTrackInfo) -> JamTrackInfo {
    JamTrackInfo {
        entry_id: v.entry_id.clone(),
        title: v.title.clone(),
        artist: v.artist.clone(),
        album: v.album.clone(),
        duration_ms: v.duration_ms,
        musicbrainz_recording_id: v.musicbrainz_recording_id.clone(),
        isrc: v.isrc.clone(),
        source_hints: v
            .source_hints
            .iter()
            .map(|(service, key)| JamSourceHint {
                service: service.clone(),
                key: key.clone(),
            })
            .collect(),
        added_by_user_id: v.added_by_user_id.clone(),
        added_by_name: v.added_by_name.clone(),
    }
}

pub fn jam_track_from_proto(v: &JamTrackInfo) -> api::JamTrackInfo {
    api::JamTrackInfo {
        entry_id: v.entry_id.clone(),
        title: v.title.clone(),
        artist: v.artist.clone(),
        album: v.album.clone(),
        duration_ms: v.duration_ms,
        musicbrainz_recording_id: v.musicbrainz_recording_id.clone(),
        isrc: v.isrc.clone(),
        source_hints: v
            .source_hints
            .iter()
            .map(|h| (h.service.clone(), h.key.clone()))
            .collect(),
        added_by_user_id: v.added_by_user_id.clone(),
        added_by_name: v.added_by_name.clone(),
    }
}

pub fn jam_member_to_proto(v: &api::JamMemberInfo) -> JamMemberInfo {
    JamMemberInfo {
        user_id: v.user_id.clone(),
        display_name: v.display_name.clone(),
        device_id: v.device_id.clone(),
        is_host: v.is_host,
        joined_at_unix_ms: v.joined_at_unix_ms,
    }
}

pub fn jam_member_from_proto(v: &JamMemberInfo) -> api::JamMemberInfo {
    api::JamMemberInfo {
        user_id: v.user_id.clone(),
        display_name: v.display_name.clone(),
        device_id: v.device_id.clone(),
        is_host: v.is_host,
        joined_at_unix_ms: v.joined_at_unix_ms,
    }
}

pub fn jam_playback_to_proto(v: &api::JamPlaybackInfo) -> JamPlaybackInfo {
    JamPlaybackInfo {
        rev: v.rev,
        current_index: v.current_index,
        playing: v.playing,
        anchor_server_ms: v.anchor_server_ms,
        anchor_position_ms: v.anchor_position_ms,
        queue: v.queue.iter().map(jam_track_to_proto).collect(),
    }
}

pub fn jam_playback_from_proto(v: &JamPlaybackInfo) -> api::JamPlaybackInfo {
    api::JamPlaybackInfo {
        rev: v.rev,
        current_index: v.current_index,
        playing: v.playing,
        anchor_server_ms: v.anchor_server_ms,
        anchor_position_ms: v.anchor_position_ms,
        queue: v.queue.iter().map(jam_track_from_proto).collect(),
    }
}

pub fn jam_public_room_to_proto(v: &api::JamPublicRoom) -> JamPublicRoom {
    JamPublicRoom {
        room_id: v.room_id.clone(),
        invite_code: v.invite_code.clone(),
        name: v.name.clone(),
        host_display_name: v.host_display_name.clone(),
        member_count: v.member_count,
        created_at_unix_ms: v.created_at_unix_ms,
    }
}

pub fn jam_public_room_from_proto(v: &JamPublicRoom) -> api::JamPublicRoom {
    api::JamPublicRoom {
        room_id: v.room_id.clone(),
        invite_code: v.invite_code.clone(),
        name: v.name.clone(),
        host_display_name: v.host_display_name.clone(),
        member_count: v.member_count,
        created_at_unix_ms: v.created_at_unix_ms,
    }
}

pub fn jam_room_to_proto(v: &api::JamRoomState) -> JamRoomState {
    JamRoomState {
        room_id: v.room_id.clone(),
        invite_code: v.invite_code.clone(),
        name: v.name.clone(),
        host_user_id: v.host_user_id.clone(),
        policy: jam_policy_to_proto(v.policy) as i32,
        playback: Some(jam_playback_to_proto(&v.playback)),
        members: v.members.iter().map(jam_member_to_proto).collect(),
        created_at_unix_ms: v.created_at_unix_ms,
        is_host: v.is_host,
        clock_offset_ms: v.clock_offset_ms,
        invite_url: v.invite_url.clone(),
        is_public: v.is_public,
    }
}

pub fn jam_room_from_proto(v: &JamRoomState) -> api::JamRoomState {
    api::JamRoomState {
        room_id: v.room_id.clone(),
        invite_code: v.invite_code.clone(),
        name: v.name.clone(),
        host_user_id: v.host_user_id.clone(),
        policy: jam_policy_from_proto(v.policy),
        playback: v
            .playback
            .as_ref()
            .map(jam_playback_from_proto)
            .unwrap_or_default(),
        members: v.members.iter().map(jam_member_from_proto).collect(),
        created_at_unix_ms: v.created_at_unix_ms,
        is_host: v.is_host,
        clock_offset_ms: v.clock_offset_ms,
        invite_url: v.invite_url.clone(),
        is_public: v.is_public,
    }
}

pub fn jam_status_to_proto(v: &api::JamStatus) -> JamStatus {
    JamStatus {
        active: v.active.as_ref().map(jam_room_to_proto),
        connected: v.connected,
        last_error: v.last_error.clone(),
    }
}

pub fn jam_status_from_proto(v: &JamStatus) -> api::JamStatus {
    api::JamStatus {
        active: v.active.as_ref().map(jam_room_from_proto),
        connected: v.connected,
        last_error: v.last_error.clone(),
    }
}

pub fn hub_sync_status_to_proto(v: &api::HubSyncStatus) -> HubSyncStatus {
    HubSyncStatus {
        enabled: v.enabled,
        connected: v.connected,
        syncing: v.syncing,
        pending_ops: v.pending_ops,
        last_server_seq: v.last_server_seq,
        last_synced_at_unix: v.last_synced_at_unix,
        last_error: v.last_error.clone(),
    }
}

pub fn hub_sync_status_from_proto(v: &HubSyncStatus) -> api::HubSyncStatus {
    api::HubSyncStatus {
        enabled: v.enabled,
        connected: v.connected,
        syncing: v.syncing,
        pending_ops: v.pending_ops,
        last_server_seq: v.last_server_seq,
        last_synced_at_unix: v.last_synced_at_unix,
        last_error: v.last_error.clone(),
    }
}

pub fn hub_queue_handoff_to_proto(v: &api::HubQueueHandoff) -> HubQueueHandoff {
    HubQueueHandoff {
        device_id: v.device_id.clone(),
        device_name: v.device_name.clone(),
        captured_at_unix_ms: v.captured_at_unix_ms,
        playing: v.playing,
        position_ms: v.position_ms,
        track_count: v.track_count,
        current_title: v.current_title.clone(),
        current_artist: v.current_artist.clone(),
        current_duration_ms: v.current_duration_ms,
    }
}

pub fn hub_queue_handoff_from_proto(v: &HubQueueHandoff) -> api::HubQueueHandoff {
    api::HubQueueHandoff {
        device_id: v.device_id.clone(),
        device_name: v.device_name.clone(),
        captured_at_unix_ms: v.captured_at_unix_ms,
        playing: v.playing,
        position_ms: v.position_ms,
        track_count: v.track_count,
        current_title: v.current_title.clone(),
        current_artist: v.current_artist.clone(),
        current_duration_ms: v.current_duration_ms,
    }
}

pub fn hub_account_key_status_to_proto(v: &api::HubAccountKeyStatus) -> HubAccountKeyStatus {
    HubAccountKeyStatus {
        present: v.present,
        fingerprint: v.fingerprint.clone(),
    }
}

pub fn hub_account_key_status_from_proto(v: &HubAccountKeyStatus) -> api::HubAccountKeyStatus {
    api::HubAccountKeyStatus {
        present: v.present,
        fingerprint: v.fingerprint.clone(),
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

        let jam = api::JamStatus {
            active: Some(api::JamRoomState {
                room_id: "r1".into(),
                invite_code: "ABC234".into(),
                name: "Friday Night".into(),
                host_user_id: "u1".into(),
                policy: api::JamControlPolicy::Everyone,
                playback: api::JamPlaybackInfo {
                    rev: 3,
                    current_index: 0,
                    playing: true,
                    anchor_server_ms: 1_700_000_000_000,
                    anchor_position_ms: 15_000,
                    queue: vec![api::JamTrackInfo {
                        entry_id: "e1".into(),
                        title: "Midnight City".into(),
                        artist: "M83".into(),
                        album: "Hurry Up".into(),
                        duration_ms: 243_000,
                        musicbrainz_recording_id: "mbid-1".into(),
                        isrc: "US12345".into(),
                        source_hints: vec![("ytmusic".into(), "dX3k_QDnzHE".into())],
                        added_by_user_id: "u1".into(),
                        added_by_name: "Alice".into(),
                    }],
                },
                members: vec![api::JamMemberInfo {
                    user_id: "u1".into(),
                    display_name: "Alice".into(),
                    device_id: "d1".into(),
                    is_host: true,
                    joined_at_unix_ms: 1_700_000_000_000,
                }],
                created_at_unix_ms: 1_700_000_000_000,
                is_host: true,
                clock_offset_ms: -12,
                invite_url: "kopuz://jam/ABC234".into(),
                is_public: true,
            }),
            connected: true,
            last_error: None,
        };
        assert_eq!(jam_status_from_proto(&jam_status_to_proto(&jam)), jam);

        let sync = api::HubSyncStatus {
            enabled: true,
            connected: true,
            syncing: false,
            pending_ops: 3,
            last_server_seq: 99,
            last_synced_at_unix: 1_700_000_000,
            last_error: None,
        };
        assert_eq!(
            hub_sync_status_from_proto(&hub_sync_status_to_proto(&sync)),
            sync
        );

        let key = api::HubAccountKeyStatus {
            present: true,
            fingerprint: "AB12-CD34".into(),
        };
        assert_eq!(
            hub_account_key_status_from_proto(&hub_account_key_status_to_proto(&key)),
            key
        );
    }
}
