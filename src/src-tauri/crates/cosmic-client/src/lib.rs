//! Client of a Cosmic Comics server.
//!
//! The same code runs in the app (reqwest over TCP, bearer token) and in the
//! browser as WebAssembly (reqwest over `fetch`, session cookie).

use cosmic_protocol::account::{
    LoginRequest, OidcRequest, OidcStart, ServerInfo, Session, SetupRequest, User,
};
use cosmic_protocol::path::VirtualPath;
use cosmic_protocol::{ErrorBody, API_ROOT, API_VERSION, CLIENT_HEADER, PRODUCT};
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// The address is not usable.
    Address(String),
    /// Nothing answered.
    Network(String),
    /// Something answered, but not a server this client can use.
    Incompatible(String),
    /// Signed out, or the session expired.
    Unauthorized,
    /// The server refused, and says why.
    Refused(ErrorBody),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The screens compare against this exact word.
            Self::Unauthorized => f.write_str("unauthorized"),
            Self::Address(m) | Self::Incompatible(m) => f.write_str(m),
            Self::Network(m) => write!(f, "The server cannot be reached: {m}"),
            Self::Refused(body) => f.write_str(&body.message),
        }
    }
}

impl std::error::Error for ClientError {}

pub type Result<T> = std::result::Result<T, ClientError>;

#[derive(Debug, Clone)]
pub struct ServerClient {
    http: reqwest::Client,
    base: String,
    token: Option<String>,
}

pub struct Media {
    pub status: u16,
    pub content_type: String,
    pub etag: Option<String>,
    pub bytes: Vec<u8>,
}

impl ServerClient {
    pub fn new(http: reqwest::Client, base: impl Into<String>, token: Option<String>) -> Self {
        Self {
            http,
            base: base.into().trim_end_matches('/').to_string(),
            token,
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// Checks that a compatible server lives at this address.
    pub async fn info(&self) -> Result<ServerInfo> {
        let response = self.send(self.request(Method::GET, "/info")).await?;
        let info: ServerInfo = response.json().await.map_err(|_| {
            ClientError::Incompatible("This address is not a Cosmic Comics server".into())
        })?;
        if info.product != PRODUCT {
            return Err(ClientError::Incompatible(
                "This address is not a Cosmic Comics server".into(),
            ));
        }
        if info.api_version != API_VERSION {
            return Err(ClientError::Incompatible(format!(
                "This server (v{}) and this app speak different versions: update the older one",
                info.version
            )));
        }
        Ok(info)
    }

    pub async fn login(&self, request: &LoginRequest) -> Result<Session> {
        self.post("/auth/login", request).await
    }

    pub async fn setup(&self, request: &SetupRequest) -> Result<Session> {
        self.post("/auth/setup", request).await
    }

    /// Prepares a sign-in with the server's provider.
    pub async fn oidc_begin(&self, request: &OidcRequest) -> Result<OidcStart> {
        self.post("/auth/oidc/begin", request).await
    }

    /// Nothing until the sign-in is done in the browser.
    pub async fn oidc_poll(&self, poll: &str) -> Result<Option<Session>> {
        self.post("/auth/oidc/poll", &json!({ "poll": poll })).await
    }

    pub async fn logout(&self) -> Result<()> {
        self.send(self.request(Method::POST, "/auth/logout"))
            .await
            .map(|_| ())
    }

    pub async fn me(&self) -> Result<User> {
        read(self.send(self.request(Method::GET, "/auth/me")).await?).await
    }

    /// Runs a library command.
    pub async fn call(&self, command: &str, args: Value) -> Result<Value> {
        let args = if args.is_null() { json!({}) } else { args };
        self.post("/command", &json!({ "command": command, "args": args }))
            .await
    }

    /// Fetches the page, cover or file behind a virtual path.
    pub async fn media(&self, path: &VirtualPath, etag: Option<&str>) -> Result<Media> {
        self.media_within(path, None, etag).await
    }

    /// Like [`Self::media`], with pages reduced to about `width` pixels.
    pub async fn media_within(
        &self,
        path: &VirtualPath,
        width: Option<u32>,
        etag: Option<&str>,
    ) -> Result<Media> {
        let route = path.media_route().ok_or_else(|| {
            ClientError::Refused(ErrorBody {
                code: "not_found".into(),
                message: "Nothing to show at this address".into(),
            })
        })?;
        let mut request = self.authorize(self.http.get(format!("{}{route}", self.base)));
        if let Some(width) = width {
            request = request.query(&[("w", width)]);
        }
        if let Some(etag) = etag {
            request = request.header("if-none-match", etag);
        }
        let response = self.send(request).await?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        Ok(Media {
            status: response.status().as_u16(),
            content_type: header("content-type")
                .unwrap_or_else(|| "application/octet-stream".into()),
            etag: header("etag"),
            bytes: response.bytes().await.map_err(network)?.to_vec(),
        })
    }

    fn request(&self, method: Method, route: &str) -> RequestBuilder {
        self.authorize(
            self.http
                .request(method, format!("{}{API_ROOT}{route}", self.base)),
        )
    }

    fn authorize(&self, request: RequestBuilder) -> RequestBuilder {
        let request = request.header(CLIENT_HEADER, "1");
        match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    async fn post<T: DeserializeOwned>(&self, route: &str, body: &impl Serialize) -> Result<T> {
        read(
            self.send(self.request(Method::POST, route).json(body))
                .await?,
        )
        .await
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response> {
        let response = request.send().await.map_err(network)?;
        let status = response.status();
        if status.is_success() || status == StatusCode::NOT_MODIFIED {
            return Ok(response);
        }
        let body = response.json::<ErrorBody>().await.ok();
        Err(match body {
            Some(body) if body.code == "unauthorized" => ClientError::Unauthorized,
            Some(body) => ClientError::Refused(body),
            None => {
                ClientError::Incompatible(format!("Unexpected answer from the server ({status})"))
            }
        })
    }
}

async fn read<T: DeserializeOwned>(response: Response) -> Result<T> {
    response
        .json()
        .await
        .map_err(|e| ClientError::Incompatible(format!("Unreadable answer: {e}")))
}

fn network(e: reqwest::Error) -> ClientError {
    // The URL is noise for the reader, and the source holds the real reason.
    let e = e.without_url();
    let mut reason: &dyn std::error::Error = &e;
    while let Some(source) = reason.source() {
        reason = source;
    }
    ClientError::Network(reason.to_string())
}

/// Addresses to try for what the user typed. Without a scheme, HTTPS goes first
/// and plain HTTP second, as home servers often have no certificate.
pub fn candidate_urls(input: &str) -> Result<Vec<String>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ClientError::Address("Enter the server address".into()));
    }
    if trimmed.contains("://") {
        return Ok(vec![normalize_url(trimmed)?]);
    }
    Ok(vec![
        normalize_url(&format!("https://{trimmed}"))?,
        normalize_url(&format!("http://{trimmed}"))?,
    ])
}

fn normalize_url(input: &str) -> Result<String> {
    let invalid = || ClientError::Address(format!("'{input}' is not a valid address"));
    let mut url = url::Url::parse(input).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(invalid());
    }
    url.set_query(None);
    url.set_fragment(None);
    let _ = url.set_username("");
    let _ = url.set_password(None);
    Ok(url.as_str().trim_end_matches('/').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_completed() {
        assert_eq!(
            candidate_urls(" books.local:5577 ").unwrap(),
            vec!["https://books.local:5577", "http://books.local:5577"]
        );
        assert_eq!(
            candidate_urls("http://10.0.0.2:5577/comics/?x=1#y").unwrap(),
            vec!["http://10.0.0.2:5577/comics"]
        );
        assert!(candidate_urls("").is_err());
        assert!(candidate_urls("ftp://x").is_err());
    }
}
