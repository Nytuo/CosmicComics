//! What Tauri's Rust side is to the app, this is to the browser: the screens
//! call it instead of a native backend, and it answers from the server the page
//! was loaded from. The session is an HttpOnly cookie, so no token ever reaches
//! JavaScript.

use cosmic_client::ServerClient;
use cosmic_protocol::account::{LoginRequest, OidcRequest, SetupRequest};
use cosmic_protocol::command::LibraryCommand;
use cosmic_protocol::path::VirtualPath;
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct WebClient {
    client: ServerClient,
}

fn to_js(value: &impl Serialize) -> Result<JsValue, JsValue> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(JsValue::from)
}

/// The screens expect plain strings, as Tauri commands reject with.
fn to_error(e: impl ToString) -> JsValue {
    JsValue::from_str(&e.to_string())
}

fn login_request(username: String, password: String) -> LoginRequest {
    LoginRequest {
        username,
        password,
        device: "Browser".into(),
        cookie: true,
    }
}

#[wasm_bindgen]
impl WebClient {
    /// `base` is where the page was loaded from, without a trailing slash.
    #[wasm_bindgen(constructor)]
    pub fn new(base: String) -> WebClient {
        WebClient {
            client: ServerClient::new(reqwest::Client::new(), base, None),
        }
    }

    /// Whether the server implements this command.
    pub fn supports(&self, command: &str) -> bool {
        LibraryCommand::NAMES.contains(&command)
    }

    pub async fn call(&self, command: String, args: JsValue) -> Result<JsValue, JsValue> {
        let args = if args.is_undefined() || args.is_null() {
            serde_json::Value::Null
        } else {
            serde_wasm_bindgen::from_value(args).map_err(to_error)?
        };
        let answer = self.client.call(&command, args).await.map_err(to_error)?;
        to_js(&answer)
    }

    /// Address of a page, a cover or a book file, or nothing when `path` is not
    /// one of the server's.
    #[wasm_bindgen(js_name = mediaUrl)]
    pub fn media_url(&self, path: &str) -> Option<String> {
        let route = VirtualPath::parse(path)?.media_route()?;
        Some(format!("{}{route}", self.client.base()))
    }

    pub async fn info(&self) -> Result<JsValue, JsValue> {
        to_js(&self.client.info().await.map_err(to_error)?)
    }

    pub async fn me(&self) -> Result<JsValue, JsValue> {
        to_js(&self.client.me().await.map_err(to_error)?)
    }

    pub async fn login(&self, username: String, password: String) -> Result<JsValue, JsValue> {
        let request = login_request(username, password);
        to_js(&self.client.login(&request).await.map_err(to_error)?.user)
    }

    pub async fn setup(
        &self,
        code: String,
        username: String,
        password: String,
    ) -> Result<JsValue, JsValue> {
        let request = SetupRequest {
            code,
            login: login_request(username, password),
        };
        to_js(&self.client.setup(&request).await.map_err(to_error)?.user)
    }

    /// Address to go to, to sign in with the server's provider.
    #[wasm_bindgen(js_name = oidcAddress)]
    pub async fn oidc_address(&self) -> Result<String, JsValue> {
        let request = OidcRequest {
            device: String::new(),
            app: false,
        };
        let start = self.client.oidc_begin(&request).await;
        Ok(start.map_err(to_error)?.url)
    }

    pub async fn logout(&self) -> Result<(), JsValue> {
        self.client.logout().await.map_err(to_error)
    }
}
