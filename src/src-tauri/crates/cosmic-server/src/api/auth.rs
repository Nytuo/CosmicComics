use crate::accounts::{is_key, SESSION_DAYS};
use crate::error::{Error, Result};
use crate::state::{AppState, Shared};
use axum::extract::{ConnectInfo, FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::prelude::{Engine, BASE64_STANDARD as BASE64};
use cosmic_protocol::account::{LoginRequest, ServerInfo, Session, SetupRequest, User};
use cosmic_protocol::{API_VERSION, CLIENT_HEADER, PRODUCT};
use std::net::SocketAddr;
use subtle::ConstantTimeEq;

const COOKIE: &str = "cosmic_session";

/// The signed-in user behind a request.
pub struct Signed {
    pub user: User,
    /// Empty when the request carries a password or an app key.
    pub token: String,
}

impl FromRequestParts<Shared> for Signed {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &Shared) -> Result<Self> {
        if let Some(key) = parts.headers.get("x-api-key") {
            let key = key.to_str().map_err(|_| Error::Unauthorized)?;
            return Ok(Self::with_key(state.accounts.owner_of(key).await?.user));
        }
        let basic = basic(&parts.headers);
        let token = match bearer(&parts.headers) {
            Some(token) if is_key(&token) => {
                return Ok(Self::with_key(state.accounts.owner_of(&token).await?.user));
            }
            Some(token) => token,
            None => {
                // Browsers attach the cookie to requests other sites make. Those
                // sites cannot add this header, so nothing changes without it.
                let safe = parts.method == Method::GET || parts.method == Method::HEAD;
                if !safe && !parts.headers.contains_key(CLIENT_HEADER) {
                    return Err(Error::Forbidden);
                }
                if let Some((name, password)) = basic {
                    let Ok(Visitor(from)) = Visitor::from_request_parts(parts, state).await;
                    let user = state.accounts.basic(&name, &password, &from).await?;
                    return Ok(Self::with_key(user));
                }
                cookie(&parts.headers, COOKIE).ok_or(Error::Unauthorized)?
            }
        };
        Ok(Self {
            user: state.accounts.authenticate(&token).await?,
            token,
        })
    }
}

impl Signed {
    fn with_key(user: User) -> Self {
        let token = String::new();
        Self { user, token }
    }
}

fn basic(headers: &HeaderMap) -> Option<(String, String)> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let value = BASE64.decode(value.strip_prefix("Basic ")?.trim()).ok()?;
    let value = String::from_utf8(value).ok()?;
    let (name, password) = value.split_once(':')?;
    Some((name.into(), password.into()))
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    value.strip_prefix("Bearer ").map(str::to_string)
}

pub fn cookie(headers: &HeaderMap, called: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == called)
        .map(|(_, value)| value.to_string())
}

/// Address of the visitor, to slow down password guessing.
pub struct Visitor(String);

impl FromRequestParts<Shared> for Visitor {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Shared,
    ) -> std::result::Result<Self, Self::Rejection> {
        // The proxy adds the address it saw last. What comes before it was sent
        // by the visitor, and proves nothing.
        let forwarded = parts
            .headers
            .get("x-forwarded-for")
            .filter(|_| state.config.trust_proxy)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .map(|ip| ip.trim().to_string());
        let direct = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|info| info.0.ip().to_string());
        Ok(Self(forwarded.or(direct).unwrap_or_default()))
    }
}

/// Address the visitor used, without a slash at the end.
pub fn origin(state: &AppState, headers: &HeaderMap) -> String {
    if let Some(url) = &state.config.public_url {
        return url.clone();
    }
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let scheme = if is_https(state, headers) {
        "https"
    } else {
        "http"
    };
    format!("{scheme}://{}", host.unwrap_or("localhost"))
}

pub fn is_https(state: &AppState, headers: &HeaderMap) -> bool {
    state.config.trust_proxy
        && headers
            .get("x-forwarded-proto")
            .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"https"))
}

pub fn session_cookie(token: &str, secure: &str) -> String {
    let age = SESSION_DAYS * 24 * 3600;
    format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{secure}")
}

/// Gives the session to the client: in the body for the app, in a cookie that
/// scripts cannot read for browsers.
fn open(
    state: &AppState,
    headers: &HeaderMap,
    user: User,
    token: String,
    cookie: bool,
) -> Response {
    if !cookie {
        let token = Some(token);
        return Json(Session { user, token }).into_response();
    }
    let secure = if is_https(state, headers) {
        "; Secure"
    } else {
        ""
    };
    (
        [(header::SET_COOKIE, session_cookie(&token, secure))],
        Json(Session { user, token: None }),
    )
        .into_response()
}

pub async fn info(State(state): State<Shared>) -> Result<Json<ServerInfo>> {
    Ok(Json(ServerInfo {
        id: state.id.clone(),
        name: state.config.name.clone(),
        product: PRODUCT.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: API_VERSION,
        oidc: state.oidc.as_ref().map(|o| o.settings.name.clone()),
        setup_required: state.accounts.is_empty().await?,
    }))
}

pub async fn login(
    State(state): State<Shared>,
    Visitor(from): Visitor,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Result<Response> {
    let (user, token) = state
        .accounts
        .login(&request.username, &request.password, &request.device, &from)
        .await?;
    Ok(open(&state, &headers, user, token, request.cookie))
}

pub async fn setup(
    State(state): State<Shared>,
    Visitor(from): Visitor,
    headers: HeaderMap,
    Json(request): Json<SetupRequest>,
) -> Result<Response> {
    if !state.accounts.is_empty().await? {
        return Err(Error::Forbidden);
    }
    let key = format!("setup:{from}");
    state.accounts.check_attempts(&key)?;
    let code = request.code.trim().to_uppercase();
    if !bool::from(code.as_bytes().ct_eq(state.setup_code.as_bytes())) {
        state.accounts.failed_attempt(&key);
        return Err(Error::invalid(
            "The setup code is not right. It is printed in the server's log",
        ));
    }
    let login = request.login;
    let user = state
        .accounts
        .create_first_admin(&login.username, &login.password)
        .await?;
    let token = state.accounts.open_session(&user.id, &login.device).await?;
    Ok(open(&state, &headers, user, token, login.cookie))
}

pub async fn logout(State(state): State<Shared>, signed: Signed) -> Result<Response> {
    state.accounts.logout(&signed.token).await?;
    let expired = format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0");
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, expired)]).into_response())
}

pub async fn me(signed: Signed) -> Json<User> {
    Json(signed.user)
}
