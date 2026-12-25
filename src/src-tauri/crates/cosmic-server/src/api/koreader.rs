use crate::error::{Error, Result};
use crate::koreader::{reached_at, Position};
use crate::state::Shared;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::Utc;
use cosmic_protocol::account::User;
use serde::Deserialize;
use serde_json::{json, Value};

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/users/create", post(create))
        .route("/users/auth", get(authorize))
        .route("/syncs/progress", put(save))
        .route("/syncs/progress/{document}", get(load))
        .route(
            "/healthcheck",
            get(|| async { Json(json!({ "state": "OK" })) }),
        )
        .fallback(|| async { Error::NotFound("Address") })
}

/// KOReader sends the MD5 of what was typed as a password: an app key.
struct Reader(User);

impl FromRequestParts<Shared> for Reader {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &Shared) -> Result<Self> {
        let get = |name| parts.headers.get(name).and_then(|v| v.to_str().ok());
        let (Some(name), Some(key)) = (get("x-auth-user"), get("x-auth-key")) else {
            return Err(Error::Unauthorized);
        };
        Ok(Self(state.accounts.authenticate_reader(name, key).await?))
    }
}

async fn create() -> (StatusCode, Json<Value>) {
    let message = "Sign in instead, with an app key as the password";
    (
        StatusCode::PAYMENT_REQUIRED,
        Json(json!({ "message": message })),
    )
}

async fn authorize(_reader: Reader) -> Json<Value> {
    Json(json!({ "authorized": "OK" }))
}

#[derive(Deserialize)]
struct Update {
    document: String,
    progress: Value,
    percentage: f64,
    #[serde(default)]
    device: String,
    #[serde(default)]
    device_id: String,
}

async fn save(
    State(state): State<Shared>,
    Reader(user): Reader,
    Json(update): Json<Update>,
) -> Result<Json<Value>> {
    if update.document.len() > 200 {
        return Err(Error::invalid("This document has too long a name"));
    }
    let now = Utc::now();
    let position = Position {
        progress: match update.progress {
            Value::String(text) => text,
            other => other.to_string(),
        },
        percentage: update.percentage.clamp(0.0, 1.0),
        document: update.document,
        device: update.device,
        device_id: update.device_id,
        timestamp: now.timestamp(),
    };
    state.koreader.save(&user.id, &position).await?;
    let answer = json!({ "document": position.document, "timestamp": position.timestamp });
    // KOReader waits five seconds at most, and the first search for a book may
    // have to look at every file.
    tokio::spawn(async move {
        let done: Result<()> = async {
            let found = state
                .koreader
                .book(&state.catalog, &state.repo, &user, &position.document)
                .await?;
            let Some((id, book)) = found else {
                return Ok(());
            };
            // A page number is exact, a share of the book is not.
            let page = position.progress.parse::<i64>().ok();
            let share = match (page, book.page_count) {
                (Some(page), count) if count > 1 => (page - 1) as f64 / (count - 1) as f64,
                _ => position.percentage,
            };
            let finished = position.percentage >= 0.995;
            state
                .reading
                .reached(&user.id, &id, share, book.page_count, finished, now)
                .await
        }
        .await;
        if let Err(e) = done {
            tracing::warn!("A position from KOReader was not recorded: {e:?}");
        }
    });
    Ok(Json(answer))
}

async fn load(
    State(state): State<Shared>,
    Reader(user): Reader,
    Path(document): Path<String>,
) -> Result<Json<Value>> {
    let kept = state.koreader.position(&user.id, &document).await?;
    let search = {
        let (state, user, document) = (state.clone(), user.clone(), document.clone());
        async move {
            let (catalog, repo) = (&state.catalog, &state.repo);
            state.koreader.book(catalog, repo, &user, &document).await
        }
    };
    // The search goes on when it takes too long, and is over the next time.
    let search = tokio::spawn(search);
    let found = tokio::time::timeout(std::time::Duration::from_secs(3), search).await;
    let found = found.ok().and_then(|f| f.ok()).transpose()?.flatten();
    if let Some((id, book)) = found.filter(|(_, book)| book.page_count > 1) {
        let own = state.reading.state(&user.id, &id).await?;
        let newer = kept
            .as_ref()
            .is_none_or(|k| own.progressed_since(reached_at(k) + chrono::Duration::seconds(2)));
        let page = own.last_page.unwrap_or(0);
        if newer && page > 0 {
            let at = own.progress_at.as_deref().unwrap_or_default();
            let at = chrono::DateTime::parse_from_rfc3339(at).unwrap_or_default();
            return Ok(Json(json!({
                "document": document,
                "progress": (page + 1).to_string(),
                "percentage": page as f64 / (book.page_count - 1) as f64,
                "device": state.config.name,
                "device_id": state.id,
                "timestamp": at.timestamp(),
            })));
        }
    }
    Ok(Json(match kept {
        Some(position) => serde_json::to_value(position)?,
        None => json!({}),
    }))
}
