//! Wire types for Kopuzer hub accounts, authentication, passkeys, and linked devices.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HubOauthProvider {
    Google,
    Apple,
    Facebook,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubLinkedIdentity {
    pub provider: HubOauthProvider,
    pub email: String,
    pub email_verified: bool,
    pub linked_at_unix: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubUserProfile {
    pub user_id: String,
    pub email: String,
    pub email_verified: bool,
    pub display_name: String,
    pub avatar_url: String,
    pub has_password: bool,
    pub linked_identities: Vec<HubLinkedIdentity>,
    pub created_at_unix: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubDeviceInfo {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub created_at_unix: i64,
    pub last_seen_at_unix: i64,
    pub is_current: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubPasskeyInfo {
    pub id: String,
    pub name: String,
    pub created_at_unix: i64,
    pub last_used_at_unix: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubPasskeyChallenge {
    pub challenge_id: String,
    pub options_json: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubOauthStart {
    pub authorization_url: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubOauthCompleteRequest {
    pub provider: HubOauthProvider,
    pub code: String,
    pub redirect_uri: String,
    pub state: String,
    pub code_verifier: String,
    pub id_token: String,
    pub access_token: String,
    pub display_name_hint: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubAuthResult {
    pub user: HubUserProfile,
    pub device: HubDeviceInfo,
    pub linked_existing_account: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubStatus {
    pub signed_in: bool,
    pub hub_url: String,
    pub device_id: String,
    pub user: Option<HubUserProfile>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum JamControlPolicy {
    #[default]
    HostTransportSharedQueue,
    Everyone,
    HostOnly,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JamTrackInfo {
    pub entry_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub musicbrainz_recording_id: String,
    pub isrc: String,
    pub source_hints: Vec<(String, String)>,
    pub added_by_user_id: String,
    pub added_by_name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JamMemberInfo {
    pub user_id: String,
    pub display_name: String,
    pub device_id: String,
    pub is_host: bool,
    pub joined_at_unix_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JamPlaybackInfo {
    pub rev: u64,
    pub current_index: u32,
    pub playing: bool,
    pub anchor_server_ms: i64,
    pub anchor_position_ms: u64,
    pub queue: Vec<JamTrackInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JamRoomState {
    pub room_id: String,
    pub invite_code: String,
    pub name: String,
    pub host_user_id: String,
    pub policy: JamControlPolicy,
    pub playback: JamPlaybackInfo,
    pub members: Vec<JamMemberInfo>,
    pub created_at_unix_ms: i64,
    pub is_host: bool,
    pub clock_offset_ms: i64,
    pub invite_url: String,
    /// Listed in the hub's public room directory.
    pub is_public: bool,
}

/// A room the hub lists publicly, joinable by its invite code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JamPublicRoom {
    pub room_id: String,
    pub invite_code: String,
    pub name: String,
    pub host_display_name: String,
    pub member_count: u32,
    pub created_at_unix_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JamStatus {
    pub active: Option<JamRoomState>,
    pub connected: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubSyncStatus {
    pub enabled: bool,
    pub connected: bool,
    pub syncing: bool,
    pub pending_ops: u64,
    pub last_server_seq: u64,
    pub last_synced_at_unix: i64,
    pub last_error: Option<String>,
}

/// Another device's last queue, offered as "continue from <device>".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubQueueHandoff {
    pub device_id: String,
    pub device_name: String,
    pub captured_at_unix_ms: i64,
    /// Whether that device was playing when it wrote the queue.
    pub playing: bool,
    pub position_ms: u64,
    pub track_count: u32,
    pub current_title: String,
    pub current_artist: String,
    pub current_duration_ms: Option<u64>,
}

/// Whether this device holds the account's end-to-end key. The fingerprint is
/// empty without one; it is safe to show and lets the user compare devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubAccountKeyStatus {
    pub present: bool,
    pub fingerprint: String,
}
