use super::auth::origin;
use super::library::{cover_file, send_file};
use crate::catalog::record_id;
use crate::error::{Error, Result};
use crate::state::Shared;
use crate::{epub, kobo, random_hex};
use axum::body::{to_bytes, Body};
use axum::extract::{Path, Request, State};
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use cosmic_protocol::path::{Target, VirtualPath};
use serde_json::{json, Value};

const TOKEN: &str = "x-kobo-synctoken";
const MAX_BODY: usize = 1024 * 1024;

async fn body(request: Request<Body>) -> Result<Value> {
    let bytes = to_bytes(request.into_body(), MAX_BODY).await?;
    Ok(serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

/// Everything the device asks for. The key is in the address because the
/// device cannot be told to send anything else.
pub async fn serve(
    State(state): State<Shared>,
    Path((key, path)): Path<(String, String)>,
    request: Request<Body>,
) -> Result<Response> {
    let owner = state.accounts.owner_of(&key).await?;
    let base = format!("{}/kobo/{key}", origin(&state, request.headers()));
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let method = request.method().clone();
    let answer = match (method, parts.as_slice()) {
        (_, ["v1", "initialization"]) => {
            let headers = [("x-kobo-apitoken", "e30=")];
            return Ok((headers, Json(kobo::resources(&base))).into_response());
        }
        (Method::POST, ["v1", "auth", "device" | "refresh"]) => {
            let asked = body(request).await?;
            json!({
                "AccessToken": random_hex::<24>(),
                "RefreshToken": random_hex::<24>(),
                "TokenType": "Bearer",
                "TrackingId": random_hex::<16>(),
                "UserKey": asked["UserKey"].as_str().unwrap_or_default(),
            })
        }
        (_, ["v1", "library", "sync"]) => {
            let token = request.headers().get(TOKEN).and_then(|v| v.to_str().ok());
            let changes = kobo::sync(&state, &owner, &base, token).await?;
            let mut response = Json(changes.items).into_response();
            let headers = response.headers_mut();
            headers.insert(TOKEN, changes.token.parse()?);
            if changes.more {
                headers.insert("x-kobo-sync", "continue".parse()?);
            }
            return Ok(response);
        }
        (Method::GET, ["v1", "library", id, "metadata"]) => {
            kobo::metadata(&state, &owner, &base, id).await?
        }
        (Method::GET, ["v1", "library", id, "state"]) => {
            kobo::reading_state(&state, &owner, id).await?
        }
        (Method::PUT, ["v1", "library", id, "state"]) => {
            let sent = body(request).await?;
            kobo::save_state(&state, &owner, id, &sent).await?
        }
        (Method::DELETE, ["v1", "library", id]) if *id != "tags" => {
            kobo::decline(&state, &owner, id).await?;
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        (Method::GET, ["v1", "user", "loyalty", "benefits"]) => json!({ "Benefits": {} }),
        (_, ["v1", "analytics", "gettests"]) => {
            let user = request.headers().get("x-kobo-userkey");
            let user = user.and_then(|v| v.to_str().ok()).unwrap_or_default();
            json!({ "Result": "Success", "TestKey": user, "Tests": {} })
        }
        (Method::GET, ["download", id, _]) => {
            let (book, _) = state.catalog.stored_book(&owner.user, id).await?;
            let file = state.catalog.file_of(&owner.user, id).await?;
            let id = record_id(&book.id);
            let file = if crate::pages::is_ebook(&file) {
                file
            } else {
                epub::of_comic(&state.pages, &file, &id, &book.title).await?
            };
            return send_file(file, request).await;
        }
        (Method::GET, [id, _, _, .., "image.jpg"]) => {
            let book = kobo::find(&state, &owner, id).await?;
            let cover = book.cover_url.as_deref().unwrap_or_default();
            if let Some(Target::Cover { file }) = VirtualPath::parse(cover).map(|p| p.target) {
                if let Ok(response) = cover_file(&state, &file, request.headers()).await {
                    return Ok(response);
                }
            }
            let id = record_id(&book.id);
            let file = state.catalog.file_of(&owner.user, &id).await?;
            let page = state.pages.page_within(&file, 0, 800).await?;
            return Ok(([(header::CONTENT_TYPE, page.content_type)], page.bytes).into_response());
        }
        // The rest is about the store, which this is not.
        (Method::GET | Method::POST | Method::PUT, _) => json!({}),
        _ => return Err(Error::NotFound("Address")),
    };
    Ok(Json(answer).into_response())
}
