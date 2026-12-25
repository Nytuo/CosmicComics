//! The browser's side of signing in with a provider.

use super::auth::{cookie, is_https, session_cookie};
use crate::error::{Error, Result};
use crate::oidc::{Identity, Oidc, Purpose};
use crate::state::{AppState, Shared};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Json};
use cosmic_protocol::account::{OidcRequest, OidcStart, Session};
use cosmic_protocol::API_ROOT;
use serde::Deserialize;

const COOKIE: &str = "cosmic_oidc";

fn service(state: &AppState) -> Result<&Oidc> {
    state
        .oidc
        .as_ref()
        .ok_or(Error::NotFound("Sign-in service"))
}

pub fn address(state: &AppState, id: &str) -> String {
    let base = state.config.public_url.as_deref().unwrap_or_default();
    format!("{base}{API_ROOT}/auth/oidc/go/{id}")
}

pub async fn begin(
    State(state): State<Shared>,
    Json(request): Json<OidcRequest>,
) -> Result<Json<OidcStart>> {
    let oidc = service(&state)?;
    if state.accounts.is_empty().await? {
        return Err(Error::invalid("Create the first administrator first"));
    }
    let device = request.device.chars().take(60).collect();
    let started = oidc.begin(if request.app {
        Purpose::App { device }
    } else {
        Purpose::Browser
    })?;
    Ok(Json(OidcStart {
        url: address(&state, &started.id),
        code: started.code,
        poll: started.poll,
    }))
}

#[derive(Deserialize)]
pub struct Poll {
    poll: String,
}

/// Nothing until the sign-in is done in the browser.
pub async fn poll(
    State(state): State<Shared>,
    Json(Poll { poll }): Json<Poll>,
) -> Result<Json<Option<Session>>> {
    let Some((uid, device)) = service(&state)?.poll(&poll)? else {
        return Ok(Json(None));
    };
    let user = state.accounts.get(&uid).await?;
    let token = Some(state.accounts.open_session(&uid, &device).await?);
    Ok(Json(Some(Session { user, token })))
}

pub async fn go(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let left = async { service(&state)?.leave(&id).await };
    match left.await {
        Ok((url, browser)) => {
            // Lax: the browser comes back from another site.
            let cookie = format!(
                "{COOKIE}={browser}; Path={API_ROOT}/auth/oidc; HttpOnly; SameSite=Lax; Max-Age=600{}",
                secure(&state, &headers)
            );
            ([(header::SET_COOKIE, cookie)], Redirect::to(&url)).into_response()
        }
        Err(e) => failure(e),
    }
}

fn secure(state: &AppState, headers: &HeaderMap) -> &'static str {
    let public = state.config.public_url.as_deref().unwrap_or_default();
    if is_https(state, headers) || public.starts_with("https://") {
        "; Secure"
    } else {
        ""
    }
}

#[derive(Deserialize)]
pub struct Answer {
    #[serde(default)]
    state: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

pub async fn callback(
    State(state): State<Shared>,
    Query(answer): Query<Answer>,
    headers: HeaderMap,
) -> Response {
    match arrived(&state, answer, &headers).await {
        Ok(response) => response,
        Err(e) => failure(e),
    }
}

async fn arrived(state: &AppState, answer: Answer, headers: &HeaderMap) -> Result<Response> {
    let oidc = service(state)?;
    if !answer.error.is_empty() {
        oidc.end(&answer.state);
        let reason = match answer.error_description.as_str() {
            "" => answer.error,
            text => text.to_string(),
        };
        return Err(Error::Failed(format!(
            "The sign-in service refused: {reason}"
        )));
    }
    let id = answer.state;
    let browser = cookie(headers, COOKIE).unwrap_or_default();
    let (purpose, identity) = oidc.arrive(&id, &browser, &answer.code).await?;
    let service_name = &oidc.settings.name;
    let (question, button) = match &purpose {
        Purpose::Browser => {
            oidc.end(&id);
            let user = user_of(state, oidc, &identity).await?;
            let token = state.accounts.open_session(&user, "Browser").await?;
            let cookie = session_cookie(&token, secure(state, headers));
            return Ok(([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response());
        }
        Purpose::App { device } => (
            format!("{device} wants to sign in as {}.", identity.name),
            "Sign in",
        ),
        Purpose::Link { user } => (
            format!(
                "Let {} of {service_name} sign in to the account {}?",
                identity.name,
                state.accounts.get(user).await?.name
            ),
            "Link",
        ),
    };
    let app = matches!(purpose, Purpose::App { .. });
    let (code, secret) = oidc.ask(&id, identity)?;
    let compare = if app {
        format!(
            "<p>Continue only if the app shows this code:</p><p class=code>{} {}</p>",
            &code[..3],
            &code[3..]
        )
    } else {
        String::new()
    };
    let body = format!(
        "<p>{}</p>{compare}<form method=post action=\"{API_ROOT}/auth/oidc/confirm\">\
         <input type=hidden name=id value=\"{}\"><input type=hidden name=secret value=\"{secret}\">\
         <button>{button}</button></form>",
        escape(&question),
        escape(&id)
    );
    Ok(page(StatusCode::OK, &body))
}

#[derive(Deserialize)]
pub struct Confirm {
    id: String,
    secret: String,
}

pub async fn confirm(State(state): State<Shared>, Form(form): Form<Confirm>) -> Response {
    let finished = async {
        let oidc = service(&state)?;
        let (purpose, identity) = oidc.confirmed(&form.id, &form.secret)?;
        match purpose {
            Purpose::Link { user } => {
                oidc.end(&form.id);
                state.accounts.link(&user, &identity.subject).await
            }
            _ => {
                let user = user_of(&state, oidc, &identity).await?;
                oidc.finish(&form.id, user);
                Ok(())
            }
        }
    };
    match finished.await {
        Ok(()) => page(StatusCode::OK, "<p>All set. You can close this page.</p>"),
        Err(e) => failure(e),
    }
}

/// Accounts are never matched by name: anyone could pick the name of the
/// administrator at the provider.
async fn user_of(state: &AppState, oidc: &Oidc, identity: &Identity) -> Result<String> {
    if let Some(user) = state.accounts.linked_to(&identity.subject).await? {
        return Ok(user);
    }
    if !oidc.settings.signup {
        return Err(Error::invalid(format!(
            "No account here is linked to {}. Sign in with your password, then link it from your account",
            identity.name
        )));
    }
    let user = state
        .accounts
        .create_linked(&identity.name, &identity.subject)
        .await?;
    tracing::info!("Created the account '{}' at its first sign-in", user.name);
    Ok(user.id)
}

fn failure(error: Error) -> Response {
    if let Error::Internal(e) = &error {
        tracing::error!("{e:#}");
    }
    let (status, _, message) = error.parts();
    page(status, &format!("<p>{}</p>", escape(&message)))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn page(status: StatusCode, body: &str) -> Response {
    let html = format!(
        "<!doctype html><html lang=en><meta charset=utf-8>\
         <meta name=viewport content=\"width=device-width\"><title>Cosmic Comics</title>\
         <style>body{{font:1rem/1.5 system-ui;background:#0d0d0d;color:#eee;display:grid;\
         place-items:center;min-height:100vh;margin:0}}main{{max-width:24rem;padding:2rem;\
         text-align:center}}.code{{font-size:2rem;letter-spacing:.1em}}button{{font:inherit;\
         padding:.6rem 1.5rem;border:0;border-radius:.5rem;cursor:pointer}}a{{color:inherit}}\
         </style><main>{body}<p><a href=\"/\">Cosmic Comics</a></p></main>"
    );
    let policy =
        "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'";
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, policy),
            (header::CACHE_CONTROL, "no-store"),
        ],
        html,
    )
        .into_response()
}
