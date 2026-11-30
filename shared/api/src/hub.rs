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
