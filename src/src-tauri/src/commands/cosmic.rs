//! Commands that link the app to Cosmic Comics servers.

use crate::commands::state::AppState;
use crate::services::cosmic_offline::{self as offline, Kept, Offline, Progress};
use crate::services::cosmic_servers::{http, CosmicServer, CosmicServerInfo, CosmicStore};
use cosmic_client::{candidate_urls, ClientError, ServerClient};
use cosmic_protocol::account::{LoginRequest, OidcRequest, OidcStart, ServerInfo, Session, SetupRequest};
use cosmic_protocol::path::{Target, VirtualPath};
use cosmic_protocol::scope;
use serde::Serialize;
use serde_json::Value;
use std::borrow::Cow;
use tauri::http::{header, Response, StatusCode, Uri};
use tauri::{AppHandle, Emitter, Manager, State};
use tracing::{info, warn};

pub const SCHEME: &str = "cosmicsrv";

fn err(e: impl ToString) -> String {
    e.to_string()
}

async fn store(state: &AppState) -> CosmicStore {
    CosmicStore::new(&state.config.lock().await.base_path)
}

async fn offline_copies(state: &AppState, server_id: &str) -> Offline {
    Offline::new(&state.config.lock().await.base_path, server_id)
}

async fn signed_in(state: &AppState, server_id: &str) -> Result<CosmicServer, String> {
    store(state)
        .await
        .get(server_id)
        .ok_or_else(|| ClientError::Unauthorized.to_string())
}

#[derive(Serialize)]
pub struct FoundServer {
    pub url: String,
    #[serde(flatten)]
    pub info: ServerInfo,
}

/// Finds the server behind what the user typed.
async fn find(address: &str, allow_insecure: bool) -> Result<FoundServer, ClientError> {
    let mut last = None;
    for url in candidate_urls(address)? {
        match ServerClient::new(http(allow_insecure), &url, None)
            .info()
            .await
        {
            Ok(info) => return Ok(FoundServer { url, info }),
            // Say what is wrong with the server found rather than with the next guess.
            Err(e) => match last {
                Some(ClientError::Incompatible(_)) => {}
                _ => last = Some(e),
            },
        }
    }
    Err(last.unwrap_or_else(|| ClientError::Address("Enter the server address".into())))
}

#[tauri::command]
pub async fn cosmic_find_server(
    url: String,
    allow_insecure: Option<bool>,
) -> Result<FoundServer, String> {
    find(&url, allow_insecure.unwrap_or(false))
        .await
        .map_err(err)
}

/// Signs in. With `setup_code`, creates the server's first administrator.
#[tauri::command]
pub async fn cosmic_login(
    state: State<'_, AppState>,
    url: String,
    username: String,
    password: String,
    setup_code: Option<String>,
    allow_insecure: Option<bool>,
) -> Result<CosmicServerInfo, String> {
    let allow_insecure = allow_insecure.unwrap_or(false);
    let found = find(&url, allow_insecure).await.map_err(err)?;
    let client = ServerClient::new(http(allow_insecure), &found.url, None);
    let login = LoginRequest {
        username: username.trim().to_string(),
        password,
        device: device(),
        cookie: false,
    };
    let session: Session = match setup_code {
        Some(code) => {
            let code = code.trim().to_string();
            client.setup(&SetupRequest { code, login }).await
        }
        None => client.login(&login).await,
    }
    .map_err(err)?;
    keep(&state, found, session, allow_insecure).await
}

fn device() -> String {
    format!("Cosmic Comics ({})", std::env::consts::OS)
}

/// Starts signing in with the provider of a server. The rest happens in the
/// browser, at the address this gives.
#[tauri::command]
pub async fn cosmic_oidc_begin(
    url: String,
    allow_insecure: Option<bool>,
) -> Result<OidcStart, String> {
    let client = ServerClient::new(http(allow_insecure.unwrap_or(false)), &url, None);
    let request = OidcRequest {
        device: device(),
        app: true,
    };
    let start = client.oidc_begin(&request).await.map_err(err)?;
    if !start.url.starts_with("https://") && !start.url.starts_with("http://") {
        return Err("The server gave an unusable address".into());
    }
    Ok(start)
}

/// The server, once the browser is done.
#[tauri::command]
pub async fn cosmic_oidc_poll(
    state: State<'_, AppState>,
    url: String,
    poll: String,
    allow_insecure: Option<bool>,
) -> Result<Option<CosmicServerInfo>, String> {
    let allow_insecure = allow_insecure.unwrap_or(false);
    let client = ServerClient::new(http(allow_insecure), &url, None);
    let Some(session) = client.oidc_poll(&poll).await.map_err(err)? else {
        return Ok(None);
    };
    let info = client.info().await.map_err(err)?;
    let server = keep(&state, FoundServer { url, info }, session, allow_insecure).await?;
    Ok(Some(server))
}

/// Remembers a session that was just opened.
async fn keep(
    state: &AppState,
    found: FoundServer,
    session: Session,
    allow_insecure: bool,
) -> Result<CosmicServerInfo, String> {
    let token = session
        .token
        .ok_or_else(|| "The server did not open a session".to_string())?;
    let server = CosmicServer {
        id: found.info.id,
        name: found.info.name,
        url: found.url,
        version: found.info.version,
        user: session.user,
        token,
        allow_insecure,
    };
    let store = store(state).await;
    let previous = store.get(&server.id);
    store.upsert(server.clone()).map_err(err)?;
    if let Some(previous) = previous {
        let _ = previous.client().logout().await;
    }
    info!("[cosmic] signed in to '{}'", server.name);
    Ok(CosmicServerInfo::from(&server))
}

#[tauri::command]
pub async fn cosmic_list_servers(
    state: State<'_, AppState>,
) -> Result<Vec<CosmicServerInfo>, String> {
    let servers = store(&state).await.servers();
    Ok(servers.iter().map(CosmicServerInfo::from).collect())
}

/// Checks the session, and picks up a new name, version or set of rights.
#[tauri::command]
pub async fn cosmic_refresh_server(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<CosmicServerInfo, String> {
    let mut server = signed_in(&state, &server_id).await?;
    let client = server.client();
    let info = client.info().await.map_err(err)?;
    if info.id != server.id {
        return Err("Another server answers at this address: remove it and add it again".into());
    }
    server.user = client.me().await.map_err(err)?;
    server.name = info.name;
    server.version = info.version;
    offline::mark_up(&server.id);
    store(&state).await.upsert(server.clone()).map_err(err)?;
    Ok(CosmicServerInfo::from(&server))
}

#[tauri::command]
pub async fn cosmic_remove_server(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<(), String> {
    let store = store(&state).await;
    if let Some(server) = store.get(&server_id) {
        // Works offline too: the session then expires by itself.
        if let Err(e) = server.client().logout().await {
            warn!("[cosmic] could not sign out of '{}': {}", server.name, e);
        }
    }
    if store.get(&server_id).is_some() {
        offline_copies(&state, &server_id)
            .await
            .remove_all()
            .map_err(err)?;
    }
    store.remove(&server_id).map_err(err)
}

/// Runs a library command on a server, under the names the app gives its items.
/// The books kept on the device answer when the server does not, or when
/// `offline` asks for them.
#[tauri::command]
pub async fn cosmic_call(
    state: State<'_, AppState>,
    server_id: String,
    command: String,
    args: Option<Value>,
    offline: Option<bool>,
) -> Result<Value, String> {
    let server = signed_in(&state, &server_id).await?;
    let copies = offline_copies(&state, &server_id).await;
    let args = args.unwrap_or_default();
    let forced = offline.unwrap_or(false);
    if forced || offline::is_down(&server.id) {
        if let Some(answer) = copies.answer(&command, &args) {
            return Ok(answer);
        }
        if forced {
            return Err("This is not available offline".into());
        }
    }
    match call_online(&server, &copies, &command, &args).await {
        Ok(answer) => Ok(answer),
        Err(e) if offline::answered(&e) => Err(err(e)),
        Err(e) => {
            if e != ClientError::Unauthorized {
                offline::mark_down(&server.id);
            }
            copies.answer(&command, &args).ok_or_else(|| err(e))
        }
    }
}

async fn call_online(
    server: &CosmicServer,
    copies: &Offline,
    command: &str,
    args: &Value,
) -> Result<Value, ClientError> {
    let client = server.client();
    if copies.has_pending() {
        copies.flush(&client).await?;
    }
    let mut sent = args.clone();
    scope::unmark(&mut sent, &server.id);
    let mut answer = client.call(command, sent).await?;
    offline::mark_up(&server.id);
    scope::mark(&mut answer, &server.id);
    copies.learn(command, args, &answer);
    Ok(answer)
}

/// Every book kept on the device, whichever server it came from.
#[tauri::command]
pub async fn cosmic_offline_list(state: State<'_, AppState>) -> Result<Vec<Kept>, String> {
    let mut all = Vec::new();
    for server in store(&state).await.servers() {
        all.extend(offline_copies(&state, &server.id).await.kept());
    }
    Ok(all)
}

/// Keeps books on the device. `key` comes back with the progress events, so
/// that a screen recognizes its own download.
#[tauri::command]
pub async fn cosmic_offline_download(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
    book_ids: Vec<String>,
    key: String,
) -> Result<(), String> {
    let server = signed_in(&state, &server_id).await?;
    let copies = offline_copies(&state, &server_id).await;
    let count = book_ids.len();
    copies
        .download(&server.client(), &book_ids, |title, index, done, total| {
            let _ = app.emit(
                "cosmic-offline-progress",
                Progress {
                    key: key.clone(),
                    title: title.into(),
                    index,
                    count,
                    done,
                    total,
                },
            );
        })
        .await
}

#[tauri::command]
pub async fn cosmic_offline_remove(
    state: State<'_, AppState>,
    server_id: String,
    book_ids: Vec<String>,
) -> Result<(), String> {
    offline_copies(&state, &server_id)
        .await
        .remove(&book_ids)
        .map_err(err)
}

fn plain(status: StatusCode, message: &str) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(Cow::Owned(message.as_bytes().to_vec()))
        .expect("plain response")
}

/// Serves `cosmicsrv://localhost/<virtual path>`: pages, covers and files.
pub async fn serve_media(app: &AppHandle, uri: &Uri) -> Response<Cow<'static, [u8]>> {
    let decoded = urlencoding::decode(uri.path())
        .map(|c| c.into_owned())
        .unwrap_or_default();
    let Some(path) = VirtualPath::parse(&format!("/{}", decoded.trim_start_matches('/'))) else {
        return plain(StatusCode::BAD_REQUEST, "not a server path");
    };
    let state = app.state::<AppState>();
    let Ok(server) = signed_in(&state, &path.server).await else {
        return plain(StatusCode::UNAUTHORIZED, "unknown server");
    };
    let copies = offline_copies(&state, &server.id).await;
    let kept = |path: &VirtualPath| {
        let media = copies.media(path)?;
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, media.content_type)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Cow::Owned(media.bytes))
            .ok()
    };
    // A cover may have been replaced since. Pages have not.
    if !matches!(path.target, Target::Cover { .. }) || offline::is_down(&server.id) {
        if let Some(response) = kept(&path) {
            return response;
        }
    }
    let width = uri.query().and_then(|query| {
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix("w=")?.parse().ok())
    });
    match server.client().media_within(&path, width, None).await {
        Ok(media) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, media.content_type)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::CACHE_CONTROL, "private, max-age=3600")
            .body(Cow::Owned(media.bytes))
            .unwrap_or_else(|_| plain(StatusCode::BAD_GATEWAY, "unreadable answer")),
        Err(ClientError::Unauthorized) => plain(StatusCode::UNAUTHORIZED, "unauthorized"),
        Err(ClientError::Refused(body)) if body.code == "not_found" => {
            plain(StatusCode::NOT_FOUND, &body.message)
        }
        Err(e) => {
            warn!("[cosmic] {}: {}", server.name, e);
            if let Some(response) = kept(&path) {
                return response;
            }
            plain(StatusCode::BAD_GATEWAY, &e.to_string())
        }
    }
}
