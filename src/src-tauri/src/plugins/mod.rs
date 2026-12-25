//! Downloaders anyone can write, add and remove. `PLUGINS.md` tells how.

mod download;
mod engine;
mod store;

use crate::commands::database::get_repo;
use crate::commands::state::AppState;
use crate::models::common::DisplayCreator;
use crate::models::{BookRecord, SeriesRecord};
use crate::providers::ProviderKind;
use crate::repositories::surreal_repo::SurrealRepo;
use engine::Manifest;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use store::{Installed, Store, INCLUDED};
use tauri::{AppHandle, Emitter, State};
use url::Url;

/// The catalog of this project. Others can be added next to it.
const CATALOG: &str =
    "https://raw.githubusercontent.com/Nytuo/CosmicComics/master/plugins/index.json";
const MAX_FILE: usize = 2 * 1024 * 1024;

/// Plugins shown to the user and not installed yet, so that what is installed
/// is what they agreed to.
static SHOWN: Lazy<Mutex<HashMap<String, (String, Option<String>)>>> = Lazy::new(Mutex::default);

fn err(e: impl ToString) -> String {
    e.to_string()
}

async fn store(state: &State<'_, AppState>) -> Store {
    Store::new(&state.config.lock().await.base_path)
}

/// Plugins run on threads that may wait.
async fn aside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(err)?
}

/// Reads a small text file of the web.
async fn fetch(address: &str) -> Result<String, String> {
    let url = Url::parse(address).map_err(|_| "This is not a web address".to_string())?;
    let host = url.host_str().unwrap_or_default().to_string();
    if !engine::allowed(&url, &[host]) {
        return Err("The address has to start with https://".into());
    }
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .user_agent(engine::AGENT)
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(err)?;
    let answer = client.get(url).send().await.map_err(err)?;
    let mut answer = answer.error_for_status().map_err(err)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(err)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_FILE {
            return Err("This file is too large".into());
        }
    }
    String::from_utf8(bytes).map_err(|_| "This is not a text file".into())
}

#[tauri::command]
pub async fn plugin_list(state: State<'_, AppState>) -> Result<Vec<Installed>, String> {
    let store = store(&state).await;
    aside(move || {
        store.prepare()?;
        Ok(store.list())
    })
    .await
}

#[derive(Serialize)]
pub struct Offer {
    /// To install exactly this.
    pub key: String,
    pub manifest: Manifest,
    /// The version it replaces.
    pub installed: Option<String>,
    /// Sites the installed version did not use.
    pub new_hosts: Vec<String>,
}

/// Reads a plugin, from its address or its text, to show it before installing.
#[tauri::command]
pub async fn plugin_inspect(
    state: State<'_, AppState>,
    url: Option<String>,
    source: Option<String>,
) -> Result<Offer, String> {
    let store = store(&state).await;
    let source = match (&url, source) {
        (_, Some(source)) => source,
        (Some(url), None) => fetch(url).await?,
        _ => return Err("Nothing to install".into()),
    };
    aside(move || {
        let manifest = engine::manifest(&source)?;
        let before = store.get(&manifest.id).ok().map(|(i, _)| i.manifest);
        let known = before.as_ref().map(|m| m.hosts.clone()).unwrap_or_default();
        let new_hosts = manifest.hosts.iter().filter(|h| !known.contains(h));
        let new_hosts = new_hosts.cloned().collect();
        let key = format!("{:x}", Sha256::digest(source.as_bytes()));
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        shown.insert(key.clone(), (source, url));
        Ok(Offer {
            key,
            manifest,
            installed: before.map(|m| m.version),
            new_hosts,
        })
    })
    .await
}

#[tauri::command]
pub async fn plugin_install(state: State<'_, AppState>, key: String) -> Result<(), String> {
    let store = store(&state).await;
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
    let (source, url) = shown.ok_or("Look at the plugin again before installing it")?;
    aside(move || {
        let id = store.install(&source, url)?;
        store.set_enabled(&id, true)
    })
    .await
}

#[tauri::command]
pub async fn plugin_remove(state: State<'_, AppState>, id: String) -> Result<(), String> {
    store(&state).await.remove(&id)
}

#[tauri::command]
pub async fn plugin_set_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    store(&state).await.set_enabled(&id, enabled)
}

#[tauri::command]
pub async fn plugin_save_settings(
    state: State<'_, AppState>,
    id: String,
    values: Map<String, Value>,
) -> Result<(), String> {
    store(&state).await.save_settings(&id, values)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Listed {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    /// Where the plugin is; empty when it comes with the app.
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub catalog: String,
}

#[derive(Deserialize)]
struct Index {
    name: String,
    plugins: Vec<Listed>,
}

#[derive(Serialize)]
pub struct Catalogs {
    pub plugins: Vec<Listed>,
    /// Those the user added.
    pub catalogs: Vec<String>,
    /// Those that did not answer, and why.
    pub failed: Vec<String>,
}

async fn read_catalog(address: &str) -> Result<Vec<Listed>, String> {
    let index: Index = serde_json::from_str(&fetch(address).await?)
        .map_err(|e| format!("This is not a catalog of plugins: {e}"))?;
    let base = Url::parse(address).map_err(err)?;
    Ok(index
        .plugins
        .into_iter()
        // Next to the catalog, or anywhere.
        .filter_map(|p| {
            let url = base.join(&p.url).ok()?.to_string();
            let catalog = index.name.clone();
            Some(Listed { url, catalog, ..p })
        })
        .collect())
}

/// Every plugin of every catalog. Those that come with the app need no network.
#[tauri::command]
pub async fn plugin_catalog(state: State<'_, AppState>) -> Result<Catalogs, String> {
    let catalogs = store(&state).await.catalogs();
    let addresses: Vec<&str> = std::iter::once(CATALOG)
        .chain(catalogs.iter().map(String::as_str))
        .collect();
    let read = futures::future::join_all(addresses.iter().map(|a| read_catalog(a))).await;
    let (mut plugins, mut failed) = (Vec::new(), Vec::new());
    for (address, result) in addresses.iter().zip(read) {
        match result {
            Ok(found) => plugins.extend(found),
            Err(e) => failed.push(format!("{address}: {e}")),
        }
    }
    let included = aside(|| {
        Ok(INCLUDED
            .iter()
            .map(|s| engine::manifest(s))
            .collect::<Vec<_>>())
    });
    for manifest in included.await?.into_iter().flatten() {
        if plugins.iter().all(|p| p.id != manifest.id) {
            plugins.push(Listed {
                id: manifest.id,
                name: manifest.name,
                description: manifest.description,
                version: manifest.version,
                url: String::new(),
                catalog: "Cosmic Comics".into(),
            });
        }
    }
    Ok(Catalogs {
        plugins,
        catalogs,
        failed,
    })
}

/// The text of a plugin that comes with the app.
#[tauri::command]
pub async fn plugin_included(id: String) -> Result<String, String> {
    aside(move || {
        let found = INCLUDED
            .iter()
            .find(|s| engine::manifest(s).is_ok_and(|m| m.id == id));
        Ok(found.ok_or("This plugin is not known")?.to_string())
    })
    .await
}

/// Adds a catalog once it was read, or takes it off the list.
#[tauri::command]
pub async fn plugin_set_catalog(
    state: State<'_, AppState>,
    url: String,
    listed: bool,
) -> Result<(), String> {
    if listed {
        read_catalog(&url).await?;
    }
    store(&state).await.set_catalog(&url, listed)
}

// --- Browsing ---

fn text_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) if !s.is_empty() => Some(s),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    #[serde(deserialize_with = "text_or_number")]
    pub number: Option<String>,
    #[serde(deserialize_with = "text_or_number")]
    pub volume: Option<String>,
    pub language: Option<String>,
    pub group: Option<String>,
    pub date: Option<String>,
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    pub id: String,
    pub title: String,
    pub cover: Option<String>,
    pub description: Option<String>,
    pub writers: Vec<String>,
    pub artists: Vec<String>,
    pub genres: Vec<String>,
    #[serde(deserialize_with = "text_or_number")]
    pub year: Option<String>,
    pub status: Option<String>,
    pub chapters: Vec<Chapter>,
}

async fn run<T: serde::de::DeserializeOwned + Send + 'static>(
    store: Store,
    id: String,
    function: &'static str,
    argument: String,
) -> Result<(Manifest, T), String> {
    aside(move || {
        let (plugin, source) = store.get(&id)?;
        if !plugin.enabled {
            return Err("This plugin is switched off".into());
        }
        let answer = engine::call(
            &source,
            &plugin.manifest,
            &plugin.values,
            function,
            &argument,
        )?;
        let answer = serde_json::from_value(answer).map_err(|e| {
            format!(
                "{} gave an answer of another shape: {e}",
                plugin.manifest.name
            )
        })?;
        Ok((plugin.manifest, answer))
    })
    .await
}

/// What is new, or what matches `query`.
#[tauri::command]
pub async fn plugin_browse(
    state: State<'_, AppState>,
    id: String,
    query: String,
) -> Result<Vec<Item>, String> {
    let function = if query.trim().is_empty() {
        "latest"
    } else {
        "search"
    };
    let (_, items) = run(store(&state).await, id, function, query).await?;
    Ok(items)
}

#[tauri::command]
pub async fn plugin_details(
    state: State<'_, AppState>,
    id: String,
    item: String,
) -> Result<Details, String> {
    let (_, details) = run(store(&state).await, id, "details", item).await?;
    Ok(details)
}

// --- Downloading ---

#[derive(Clone, Serialize)]
struct Progress {
    plugin: String,
    chapter: String,
    done: usize,
    total: usize,
}

fn chapter_name(series: &str, chapter: &Chapter) -> String {
    let number = chapter.number.as_deref().map(|n| format!("Ch.{n}"));
    let volume = chapter.volume.as_deref().map(|v| format!("Vol.{v}"));
    let title = Some(chapter.title.trim()).filter(|t| !t.is_empty());
    let parts: Vec<String> = [volume, number, title.map(str::to_string)]
        .into_iter()
        .flatten()
        .collect();
    if parts.is_empty() {
        series.to_string()
    } else {
        format!("{series} - {}", parts.join(" "))
    }
}

/// How the library knows what a plugin found. A plugin named after a source the
/// app already knew goes on with the books of that source.
fn origin(plugin: &Manifest) -> (ProviderKind, impl Fn(&str) -> String) {
    let known = (1..=10u8)
        .filter_map(ProviderKind::from_id)
        .find(|kind| kind.name() == plugin.name);
    let prefix = if known.is_some() {
        String::new()
    } else {
        format!("{}:", plugin.id)
    };
    (known.unwrap_or(ProviderKind::Manual), move |id: &str| {
        format!("{prefix}{id}")
    })
}

#[tauri::command]
pub async fn plugin_download(
    state: State<'_, AppState>,
    app: AppHandle,
    id: String,
    series: Details,
    chapter: Chapter,
) -> Result<String, String> {
    let base_path = state.config.lock().await.base_path.clone();
    let store = Store::new(&base_path);
    let (plugin, pages) =
        run::<download::Pages>(store, id.clone(), "pages", chapter.id.clone()).await?;
    let folder = Path::new(&base_path)
        .join("downloads")
        .join(&plugin.id)
        .join(download::safe_name(&series.title));
    let report = |done, total| {
        let progress = Progress {
            plugin: id.clone(),
            chapter: chapter.id.clone(),
            done,
            total,
        };
        let _ = app.emit("plugin-download", progress);
    };
    let name = chapter_name(&series.title, &chapter);
    let (path, pages) = download::download(pages, &plugin.hosts, &folder, &name, report).await?;
    let path = path.to_string_lossy().to_string();
    keep(
        &get_repo(&state).await?,
        &plugin,
        &series,
        &chapter,
        name,
        path.clone(),
        pages,
    )
    .await?;
    Ok(path)
}

fn people(series: &Details) -> Vec<DisplayCreator> {
    let named = |names: &[String], role: &str| {
        let role = role.to_string();
        names
            .iter()
            .map(move |name| DisplayCreator {
                name: name.clone(),
                role: Some(role.clone()),
                image_url: None,
            })
            .collect::<Vec<_>>()
    };
    [
        named(&series.writers, "Writer"),
        named(&series.artists, "Artist"),
    ]
    .concat()
}

/// Adds the book to the library, in its series.
async fn keep(
    repo: &SurrealRepo,
    plugin: &Manifest,
    series: &Details,
    chapter: &Chapter,
    title: String,
    path: String,
    pages: usize,
) -> Result<(), String> {
    // Two chapters that end together must not both create the series.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let (kind, external) = origin(plugin);
    let id = external(&series.id);
    let known = repo
        .get_series_by_external_id(&id, kind.id())
        .await
        .ok()
        .flatten();
    let known = match known {
        Some(known) => known,
        None => {
            let status = match series.status.as_deref() {
                Some("ongoing") => "RELEASING",
                Some("completed") => "FINISHED",
                Some("hiatus") => "HIATUS",
                Some("cancelled") => "CANCELLED",
                _ => "",
            };
            let record = SeriesRecord {
                external_id: id,
                provider_id: kind.id(),
                provider_name: plugin.name.clone(),
                title: series.title.clone(),
                cover_url: series.cover.clone(),
                bg_url: series.cover.clone(),
                description: series.description.clone(),
                status: Some(status.into()),
                start_date: series.year.clone(),
                genres: series.genres.clone(),
                staff: people(series),
                ..Default::default()
            };
            repo.create_series(record).await.map_err(err)?
        }
    };
    let external_id = external(&chapter.id);
    let books = repo.get_all_books().await.map_err(err)?;
    let again = books
        .iter()
        .any(|b| b.provider_id == kind.id() && b.external_id == external_id && b.path == path);
    if again {
        return Ok(());
    }
    let mut extra = HashMap::new();
    let mut note = |key: &str, value: &Option<String>| {
        if let Some(value) = value {
            extra.insert(key.to_string(), Value::String(value.clone()));
        }
    };
    note("volume", &chapter.volume);
    note("translated_language", &chapter.language);
    note("scanlation_group", &chapter.group);
    note("publish_at", &chapter.date);
    if kind == ProviderKind::MangaDex {
        note("mangadex_manga_id", &Some(series.id.clone()));
    }
    let record = BookRecord {
        external_id,
        provider_id: kind.id(),
        provider_name: plugin.name.clone(),
        title,
        path,
        cover_url: chapter.cover.clone().or(series.cover.clone()),
        description: series.description.clone(),
        issue_number: chapter.number.clone(),
        page_count: pages as i64,
        creators: people(series),
        series_id: known.id.map(|id| id.to_string()),
        extra,
        ..Default::default()
    };
    repo.create_book(record).await.map_err(err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_plugins_answer_may_be_incomplete() {
        let details: Details = serde_json::from_str(
            r#"{ "id": "1", "title": "Saga", "year": 2012,
                 "chapters": [{ "id": "a", "number": 1.5, "volume": "" }, { "id": "b" }] }"#,
        )
        .unwrap();
        assert_eq!(details.year.as_deref(), Some("2012"));
        assert_eq!(chapter_name("Saga", &details.chapters[0]), "Saga - Ch.1.5");
        assert_eq!(chapter_name("Saga", &details.chapters[1]), "Saga");
    }

    #[test]
    fn plugins_go_on_with_the_books_of_the_source_they_replace() {
        let mut plugin = Manifest {
            id: "mangadex".into(),
            name: "MangaDex".into(),
            ..Default::default()
        };
        let (kind, external) = origin(&plugin);
        assert_eq!(
            (kind, external("x")),
            (ProviderKind::MangaDex, "x".to_string())
        );
        plugin.name = "Another".into();
        let (kind, external) = origin(&plugin);
        assert_eq!((kind.id(), external("x")), (0, "mangadex:x".to_string()));
    }

    #[tokio::test]
    async fn downloaded_chapters_join_their_series_once() {
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(&dir.path().to_string_lossy())
            .await
            .unwrap();
        let plugin = Manifest {
            id: "example".into(),
            name: "Example".into(),
            ..Default::default()
        };
        let series: Details = serde_json::from_str(
            r#"{ "id": "s", "title": "Saga", "writers": ["Vaughan"], "genres": ["Space"],
                 "status": "ongoing", "chapters": [{ "id": "a", "number": 1 }, { "id": "b", "number": 2 }] }"#,
        )
        .unwrap();
        // The second one twice.
        for i in [0, 1, 1] {
            let chapter = &series.chapters[i];
            let name = chapter_name(&series.title, chapter);
            let path = format!("/downloads/{name}.cbz");
            keep(&repo, &plugin, &series, chapter, name, path, 20)
                .await
                .unwrap();
        }
        let found = repo.get_all_series().await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (&*found[0].external_id, &*found[0].title),
            ("example:s", "Saga")
        );
        let id = found[0].id.as_ref().map(|id| id.to_string());
        let mut books = repo.get_all_books().await.unwrap();
        books.sort_by(|a, b| a.path.cmp(&b.path));
        let numbers: Vec<_> = books.iter().map(|b| b.issue_number.as_deref()).collect();
        assert_eq!(numbers, [Some("1"), Some("2")]);
        assert!(books
            .iter()
            .all(|b| b.series_id == id && b.page_count == 20));
        assert_eq!(books[0].creators[0].name, "Vaughan");
    }

    #[test]
    fn the_example_of_the_guide_works() {
        let guide = include_str!("../../../../PLUGINS.md");
        let example = guide
            .split("```js\n")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        let about = engine::manifest(example).unwrap();
        assert_eq!((&*about.id, about.settings.len()), ("example", 2));
    }
}
