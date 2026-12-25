//! HTTP: routes, and what every response has in common.

mod auth;
mod kobo;
mod koreader;
mod library;
pub(crate) mod oidc;
mod opds;
mod web;

use crate::error::Error;
use crate::state::Shared;
use axum::http::{header, HeaderName, HeaderValue};
use axum::routing::{any, get, post};
use axum::Router;
use cosmic_protocol::API_ROOT;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;

/// Requests are small JSON documents. The largest carry an edited description.
const MAX_BODY: usize = 2 * 1024 * 1024;

pub fn router(state: Shared) -> Router {
    let api = Router::new()
        .route("/info", get(auth::info))
        .route("/auth/setup", post(auth::setup))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/auth/oidc/begin", post(oidc::begin))
        .route("/auth/oidc/poll", post(oidc::poll))
        .route("/auth/oidc/go/{id}", get(oidc::go))
        .route("/auth/oidc/callback", get(oidc::callback))
        .route("/auth/oidc/confirm", post(oidc::confirm))
        .route("/command", post(library::command))
        .route("/media/cover/{file}", get(library::cover))
        .route("/media/book/{id}", get(library::file))
        .route("/media/book/{id}/page/{index}", get(library::page))
        .fallback(|| async { Error::NotFound("Address") })
        .layer(RequestBodyLimitLayer::new(MAX_BODY));

    Router::new()
        .nest(API_ROOT, api)
        .nest("/opds", opds::router(state.clone()))
        .nest(
            "/koreader",
            koreader::router().layer(RequestBodyLimitLayer::new(MAX_BODY)),
        )
        .route("/kobo/{key}/{*path}", any(kobo::serve))
        .fallback_service(web::service(&state.config.web_dir))
        .layer(always(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(always(header::REFERRER_POLICY, "no-referrer"))
        .with_state(state)
}

fn always(name: HeaderName, value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(name, HeaderValue::from_static(value))
}
