//! Other servers' libraries, read over OPDS.

use crate::commands::state::AppState;
use crate::services::opds_service::{self as opds, Catalog, Feed, Kind, Store};
use crate::services::remote_service::{self as remote, SignIn};
use serde::Serialize;
use std::borrow::Cow;
use std::path::Path;
use tauri::http::{header, Response, StatusCode, Uri};
use tauri::{AppHandle, Emitter, Manager, State};

pub const SCHEME: &str = "opdsimg";

async fn store(state: &AppState) -> Store {
    Store::new(&state.config.lock().await.base_path)
}

/// A catalog without its password.
#[derive(Serialize)]
pub struct CatalogInfo {
    id: String,
    name: String,
    url: String,
    username: String,
    kind: Kind,
}

impl From<Catalog> for CatalogInfo {
    fn from(c: Catalog) -> Self {
        Self {
            id: c.id,
            name: c.name,
            url: c.url,
            username: c.username,
            kind: c.kind,
        }
    }
}

#[tauri::command]
pub async fn opds_list(state: State<'_, AppState>) -> Result<Vec<CatalogInfo>, String> {
    let all = store(&state).await.list();
    Ok(all.into_iter().map(CatalogInfo::from).collect())
}

/// Adds a catalog, once it has answered.
#[tauri::command]
pub async fn opds_add(
    state: State<'_, AppState>,
    url: String,
    username: String,
    password: String,
) -> Result<CatalogInfo, String> {
    let store = store(&state).await;
    let url = url.trim();
    let url = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    let mut catalog = Catalog {
        id: format!("{:016x}", rand::random::<u64>()),
        name: String::new(),
        url,
        username: username.trim().into(),
        password,
        kind: Kind::Opds,
        client: String::new(),
    };
    let known = store.list();
    if let Some(same) = known
        .iter()
        .find(|k| k.url == catalog.url && k.username == catalog.username)
    {
        catalog.id = same.id.clone();
    }
    let feed = opds::browse(&store, &catalog, &catalog.url).await?;
    let host = url::Url::parse(&catalog.url).ok();
    let host = host.and_then(|u| u.host_str().map(str::to_string));
    catalog.name = match feed.title.trim() {
        "" => host.unwrap_or_else(|| "OPDS".into()),
        title => title.to_string(),
    };
    store.save(catalog.clone())?;
    Ok(catalog.into())
}

/// Adds a share of the network or a folder, once it could be read.
#[tauri::command]
pub async fn remote_add(
    state: State<'_, AppState>,
    kind: Kind,
    url: String,
    username: String,
    password: String,
) -> Result<CatalogInfo, String> {
    let url = url.trim().trim_end_matches(['/', '\\']).to_string();
    let name = match kind {
        Kind::Smb => {
            let (server, share, folder) = remote::share_of(&url)?;
            let last = folder.rsplit('\\').next().filter(|n| !n.is_empty());
            format!("{} ({server})", last.unwrap_or(&share))
        }
        Kind::Folder if remote::icloud().is_some_and(|i| i == Path::new(&url)) => {
            "iCloud Drive".into()
        }
        Kind::Folder => Path::new(&url)
            .file_name()
            .ok_or("This is not a folder")?
            .to_string_lossy()
            .to_string(),
        _ => return Err("This has to be signed in to".into()),
    };
    let catalog = Catalog {
        id: format!("{:016x}", rand::random::<u64>()),
        name,
        url,
        username: username.trim().into(),
        password,
        kind,
        client: String::new(),
    };
    let store = store(&state).await;
    remote::browse(&store, &catalog, None).await?;
    store.save(catalog.clone())?;
    Ok(catalog.into())
}

#[tauri::command]
pub async fn remote_begin(kind: Kind, client: String) -> Result<SignIn, String> {
    remote::begin(kind, &client).await
}

/// Adds a cloud, once the reader has let the app in.
#[tauri::command]
pub async fn remote_connect(
    state: State<'_, AppState>,
    kind: Kind,
    client: String,
    secret: String,
    code: String,
) -> Result<CatalogInfo, String> {
    let catalog = remote::connect(kind, &client, &secret, &code).await?;
    store(&state).await.save(catalog.clone())?;
    Ok(catalog.into())
}

/// Where iCloud Drive is on this computer, if it is.
#[tauri::command]
pub fn remote_icloud() -> Option<String> {
    remote::icloud().map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn opds_remove(state: State<'_, AppState>, catalog_id: String) -> Result<(), String> {
    store(&state).await.remove(&catalog_id)
}

/// A feed of a catalog: its first one without a link, or the results of a
/// search when the link is a template.
#[tauri::command]
pub async fn opds_browse(
    state: State<'_, AppState>,
    catalog_id: String,
    link: Option<String>,
    query: Option<String>,
) -> Result<Feed, String> {
    let store = store(&state).await;
    let catalog = store.get(&catalog_id)?;
    if catalog.kind != Kind::Opds {
        return remote::browse(&store, &catalog, link.as_deref()).await;
    }
    let mut link = link.unwrap_or_else(|| catalog.url.clone());
    if let Some(query) = query {
        link = link.replace("{searchTerms}", &urlencoding::encode(&query));
    }
    opds::browse(&store, &catalog, &link).await
}

#[derive(Clone, Serialize)]
struct DownloadProgress {
    file: String,
    written: u64,
    total: Option<u64>,
}

#[tauri::command]
pub async fn opds_download(
    state: State<'_, AppState>,
    app: AppHandle,
    catalog_id: String,
    file: String,
    title: String,
    format: String,
) -> Result<String, String> {
    let store = store(&state).await;
    let catalog = store.get(&catalog_id)?;
    let reported = std::sync::atomic::AtomicU64::new(0);
    let report = |written: u64, total: Option<u64>| {
        use std::sync::atomic::Ordering::Relaxed;
        if written - reported.load(Relaxed) < 256 * 1024 && Some(written) != total {
            return;
        }
        reported.store(written, Relaxed);
        let progress = DownloadProgress {
            file: file.clone(),
            written,
            total,
        };
        let _ = app.emit("opds-download-progress", progress);
    };
    let path = opds::download(&store, &catalog, &file, &title, &format, report).await?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn opds_forget(
    state: State<'_, AppState>,
    catalog_id: String,
    file: String,
) -> Result<(), String> {
    store(&state).await.forget(&catalog_id, &file)
}

/// `/<catalog>/<address of the image>`
pub async fn serve_image(app: &AppHandle, uri: &Uri) -> Response<Cow<'static, [u8]>> {
    let found = async {
        let (id, link) = uri.path().trim_start_matches('/').split_once('/')?;
        let link = urlencoding::decode(link).ok()?;
        let state = app.state::<AppState>();
        let catalog = store(&state).await.get(id).ok()?;
        opds::image(&catalog, &link).await.ok()
    };
    let answer = Response::builder().header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    match found.await {
        Some((bytes, kind)) => answer
            .header(header::CONTENT_TYPE, kind)
            .header(header::CACHE_CONTROL, "private, max-age=86400")
            .body(Cow::Owned(bytes)),
        None => answer
            .status(StatusCode::NOT_FOUND)
            .body(Cow::Borrowed(&b""[..])),
    }
    .expect("image response")
}
