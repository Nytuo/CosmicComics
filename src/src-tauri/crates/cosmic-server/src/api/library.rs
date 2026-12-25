use super::auth::Signed;
use crate::commands::{self, Caller};
use crate::error::{Error, Result};
use crate::pages::{image_type, Pages};
use crate::state::{AppState, Shared};
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use cosmic_protocol::command::LibraryCommand;
use serde::Deserialize;
use serde_json::Value;
use tower::ServiceExt;
use tower_http::services::ServeFile;

/// Files come from books anyone may have made. Opened on their own, they cannot
/// run anything nor reach the session.
const UNTRUSTED: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

pub async fn command(
    State(state): State<Shared>,
    signed: Signed,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let name = body["command"].as_str().unwrap_or_default().to_string();
    if !LibraryCommand::NAMES.contains(&name.as_str()) {
        return Err(Error::invalid(format!(
            "This server does not support '{name}'"
        )));
    }
    let command: LibraryCommand =
        serde_json::from_value(body).map_err(|e| Error::invalid(format!("{name}: {e}")))?;
    let caller = Caller {
        user: &signed.user,
        session: &signed.token,
    };
    Ok(Json(commands::run(&state, caller, command).await?))
}

fn not_modified(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|known| known.split(',').any(|t| t.trim() == etag))
}

fn image(
    bytes: Vec<u8>,
    content_type: &'static str,
    etag: String,
    cache: &'static str,
) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (header::ETAG, etag),
            (header::CACHE_CONTROL, cache.to_string()),
            (header::CONTENT_SECURITY_POLICY, UNTRUSTED.to_string()),
        ],
        bytes,
    )
        .into_response()
}

fn unchanged(etag: String) -> Response {
    (StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response()
}

#[derive(Deserialize)]
pub struct PageSize {
    /// Width the reader needs, in pixels.
    pub w: Option<u32>,
}

pub async fn page(
    State(state): State<Shared>,
    signed: Signed,
    Path((id, index)): Path<(String, usize)>,
    Query(size): Query<PageSize>,
    headers: HeaderMap,
) -> Result<Response> {
    let file = state.catalog.file_of(&signed.user, &id).await?;
    let width = size.w.unwrap_or(0);
    let etag = format!("\"{}-{index}-{width}\"", Pages::version(&file)?);
    if not_modified(&headers, &etag) {
        return Ok(unchanged(etag));
    }
    let page = match size.w {
        Some(width) => state.pages.page_within(&file, index, width).await?,
        None => state.pages.page(&file, index).await?,
    };
    Ok(image(
        page.bytes,
        page.content_type,
        etag,
        "private, max-age=3600",
    ))
}

/// The whole book, for the formats the client displays itself.
pub async fn file(
    State(state): State<Shared>,
    signed: Signed,
    Path(id): Path<String>,
    request: Request<Body>,
) -> Result<Response> {
    let file = state.catalog.file_of(&signed.user, &id).await?;
    if file.is_dir() {
        return Err(Error::invalid("This book is a folder: read it by page"));
    }
    send_file(file, request).await
}

pub async fn send_file(file: std::path::PathBuf, request: Request<Body>) -> Result<Response> {
    let mut response = ServeFile::new(file).oneshot(request).await?.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(UNTRUSTED),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    Ok(response)
}

pub async fn cover(
    State(state): State<Shared>,
    _signed: Signed,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    cover_file(&state, &name, &headers).await
}

pub async fn cover_file(state: &AppState, name: &str, headers: &HeaderMap) -> Result<Response> {
    if name.starts_with('.') || name.contains(['/', '\\', ':']) {
        return Err(Error::NotFound("Cover"));
    }
    let file = std::path::Path::new(&state.repo.covers_dir).join(name);
    let missing = |_| Error::NotFound("Cover");
    let etag = format!("\"{}\"", Pages::version(&file).map_err(missing)?);
    if not_modified(headers, &etag) {
        return Ok(unchanged(etag));
    }
    let bytes = tokio::fs::read(&file)
        .await
        .map_err(|_| Error::NotFound("Cover"))?;
    let content_type = image_type(&bytes);
    // A rematch replaces a cover under the same name, so it is checked each time.
    Ok(image(bytes, content_type, etag, "private, no-cache"))
}
