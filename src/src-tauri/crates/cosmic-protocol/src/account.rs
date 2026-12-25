use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerInfo {
    /// Stable for the life of the server's data folder.
    pub id: String,
    pub name: String,
    pub product: String,
    pub version: String,
    pub api_version: u32,
    /// True until the first administrator exists.
    pub setup_required: bool,
    /// Name of the service readers can also sign in with.
    #[serde(default)]
    pub oidc: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Admin,
    #[default]
    User,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct User {
    pub id: String,
    pub name: String,
    pub role: Role,
    /// May rematch, edit and remove books and series.
    pub can_edit: bool,
    /// Libraries this user sees. `None` means all of them, present and future.
    #[serde(default)]
    pub libraries: Option<Vec<String>>,
    #[serde(default)]
    pub created_at: String,
}

impl User {
    pub fn is_admin(&self) -> bool {
        self.role == Role::Admin
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewUser {
    pub name: String,
    pub password: String,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub can_edit: bool,
    #[serde(default)]
    pub libraries: Option<Vec<String>>,
}

/// The full new state of a user. The password only changes when given.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserUpdate {
    pub name: String,
    #[serde(default)]
    pub password: Option<String>,
    pub role: Role,
    pub can_edit: bool,
    #[serde(default)]
    pub libraries: Option<Vec<String>>,
}

/// A password of its own for an app or a device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppKey {
    pub id: String,
    pub name: String,
    pub created_at: String,
    #[serde(default)]
    pub used_at: Option<String>,
}

/// The only time the key itself is shown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewKey {
    pub key: AppKey,
    pub secret: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    /// Shown in logs, e.g. "Cosmic Comics (macos)".
    #[serde(default)]
    pub device: String,
    /// Browsers ask for an HttpOnly cookie instead of a token, so that no
    /// script on the page can read the session.
    #[serde(default)]
    pub cookie: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupRequest {
    /// Printed in the server's log: proves that whoever creates the first
    /// administrator can also read it.
    pub code: String,
    #[serde(flatten)]
    pub login: LoginRequest,
}

/// Asks to sign in with the provider of the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcRequest {
    #[serde(default)]
    pub device: String,
    /// The browser that signs in is not the client itself.
    #[serde(default)]
    pub app: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcStart {
    /// To open in a browser.
    pub url: String,
    /// Both the app and the browser show it, so that nobody lets another
    /// person's app in.
    pub code: String,
    /// What the app asks for its session with.
    pub poll: String,
}

/// The provider of the server, for a user of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcLink {
    pub name: String,
    pub linked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub user: User,
    /// Missing when the session is held by a cookie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}
