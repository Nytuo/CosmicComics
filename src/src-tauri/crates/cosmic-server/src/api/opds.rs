use super::auth::{origin, Signed};
use super::library::{self, PageSize};
use crate::error::{Error, Result};
use crate::opds::{authentication, feed, manifest, search_description, Version};
use crate::state::Shared;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;

pub fn router(state: Shared) -> Router<Shared> {
    Router::new()
        .route("/", get(root))
        .route("/media/cover/{file}", get(library::cover))
        .route("/media/book/{id}/page/{index}", get(page))
        .route("/media/book/{id}/file/{name}", get(download))
        .route("/{version}", get(start))
        .route("/{version}/{*path}", get(any))
        .fallback(|| async { Error::NotFound("Feed") })
        .layer(axum::middleware::from_fn_with_state(state, challenge))
}

/// Reading apps only send a password once they are asked for one. The rest of
/// the server does not ask: browsers would show their own window.
async fn challenge(State(state): State<Shared>, request: Request, next: Next) -> Response {
    let json = request.uri().path().starts_with("/v2");
    let mut response = next.run(request).await;
    if response.status() == StatusCode::UNAUTHORIZED {
        if json {
            let body = authentication(&state.config.name).to_string();
            let kind = "application/opds-authentication+json";
            response = (
                StatusCode::UNAUTHORIZED,
                [(header::CONTENT_TYPE, kind)],
                body,
            )
                .into_response();
        }
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"Cosmic Comics\", charset=\"UTF-8\""),
        );
    }
    response
}

#[derive(Default, Deserialize)]
pub struct Options {
    page: Option<usize>,
    q: Option<String>,
    query: Option<String>,
}

async fn root(state: State<Shared>, signed: Signed, headers: HeaderMap) -> Result<Response> {
    let path = Path(("v1".to_string(), String::new()));
    any(state, signed, path, Query(Options::default()), headers).await
}

async fn start(
    state: State<Shared>,
    signed: Signed,
    Path(version): Path<String>,
    options: Query<Options>,
    headers: HeaderMap,
) -> Result<Response> {
    any(
        state,
        signed,
        Path((version, String::new())),
        options,
        headers,
    )
    .await
}

async fn any(
    State(state): State<Shared>,
    signed: Signed,
    Path((version, path)): Path<(String, String)>,
    Query(options): Query<Options>,
    headers: HeaderMap,
) -> Result<Response> {
    let version = Version::parse(&version).ok_or(Error::NotFound("Feed"))?;
    let path = path.trim_matches('/');
    let answer =
        |kind: &'static str, body: String| ([(header::CONTENT_TYPE, kind)], body).into_response();
    if version == Version::Atom && path == "search.xml" {
        let body = search_description(&state.config.name, &origin(&state, &headers));
        return Ok(answer("application/opensearchdescription+xml", body));
    }
    if version == Version::Json {
        if path == "auth" {
            let body = authentication(&state.config.name).to_string();
            return Ok(answer("application/opds-authentication+json", body));
        }
        if let Some(id) = path.strip_prefix("book/") {
            let body = manifest(&state, &signed.user, id).await?.to_string();
            return Ok(answer("application/divina+json", body));
        }
    }
    let query = options.q.or(options.query);
    let feed = feed(&state, &signed.user, path, options.page.unwrap_or(1), query).await?;
    Ok(answer(version.media_type(), feed.write(version)))
}

/// Clients that do not resize leave the width empty, or as they found it.
#[derive(Deserialize)]
struct Width {
    w: Option<String>,
}

async fn page(
    state: State<Shared>,
    signed: Signed,
    path: Path<(String, usize)>,
    Query(width): Query<Width>,
    headers: HeaderMap,
) -> Result<Response> {
    let w = width.w.and_then(|w| w.parse().ok()).filter(|w| *w > 0);
    library::page(state, signed, path, Query(PageSize { w }), headers).await
}

/// The name is part of the address for the apps that take it from there.
async fn download(
    state: State<Shared>,
    signed: Signed,
    Path((id, _name)): Path<(String, String)>,
    request: Request<Body>,
) -> Result<Response> {
    library::file(state, signed, Path(id), request).await
}
