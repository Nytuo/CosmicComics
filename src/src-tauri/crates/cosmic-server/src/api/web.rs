//! The browser client, served as plain files.

use axum::body::Body;
use axum::extract::Request;
use axum::http::{header, HeaderValue};
use axum::middleware::{map_response, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use std::path::Path;
use tower_http::services::{ServeDir, ServeFile};

/// Scripts come from the server only, plus WebAssembly. Covers may still link to
/// a provider's site, and the EPUB reader builds its pages from blobs. The data
/// that reads a language in pictures comes from jsDelivr, when asked for.
const POLICY: &str = "default-src 'self'; \
    script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline' blob:; \
    img-src 'self' data: blob: https: http:; \
    font-src 'self' data: blob:; \
    media-src 'self' blob:; \
    connect-src 'self' blob: https://cdn.jsdelivr.net; \
    worker-src 'self' blob:; \
    frame-src 'self' blob:; \
    object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'";

const NO_CLIENT: &str = "<!doctype html><meta charset=utf-8><title>Cosmic Comics</title>\
    <p>The Cosmic Comics server is running. Connect to this address from the app.</p>\
    <p>The browser client is not installed: set COSMIC_WEB_DIR to its folder.</p>";

pub fn service(dir: &Path) -> Router {
    let index = dir.join("index.html");
    if !index.is_file() {
        tracing::warn!("No browser client in {}", dir.display());
        return Router::new().fallback(get(|| async { Html(NO_CLIENT) }));
    }
    // Unknown addresses are screens of the client, which finds its own way.
    let files = ServeDir::new(dir).fallback(ServeFile::new(index));
    Router::new()
        .fallback_service(files)
        .layer(axum::middleware::from_fn(cache))
        .layer(map_response(|mut response: Response| async {
            response.headers_mut().insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(POLICY),
            );
            response
        }))
}

/// Built files carry a fingerprint in their name and never change. The others
/// must be checked, or an update would not show.
async fn cache(request: Request<Body>, next: Next) -> Response {
    let fingerprinted = request.uri().path().starts_with("/assets/");
    let mut response = next.run(request).await.into_response();
    let value = if fingerprinted && response.status().is_success() {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    response
}
