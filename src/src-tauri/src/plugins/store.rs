//! The plugins this device has, and where others are found.

use super::engine::{self, Manifest};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where a plugin that came with the app is updated from: the app.
const WITH_APP: &str = "included";

/// Plugins that come with the app, to install without looking elsewhere.
pub const INCLUDED: &[&str] = &[include_str!("../../../../plugins/mangadex.js")];

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Entry {
    /// Where its updates are. Missing for a file.
    #[serde(default)]
    url: Option<String>,
    enabled: bool,
    #[serde(default)]
    settings: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    plugins: BTreeMap<String, Entry>,
    /// Catalogs the user added.
    #[serde(default)]
    catalogs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Installed {
    #[serde(flatten)]
    pub manifest: Manifest,
    pub url: Option<String>,
    pub enabled: bool,
    pub values: Map<String, Value>,
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(base_path: &str) -> Self {
        Self {
            dir: Path::new(base_path).join("plugins"),
        }
    }

    fn state(&self) -> State {
        fs::read(self.dir.join("installed.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn change<T>(&self, change: impl FnOnce(&mut State) -> Result<T, String>) -> Result<T, String> {
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = self.state();
        let done = change(&mut state)?;
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let file = self.dir.join("installed.json");
        let partial = file.with_extension("tmp");
        let json = serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?;
        fs::write(&partial, json).map_err(|e| e.to_string())?;
        fs::rename(partial, file).map_err(|e| e.to_string())?;
        Ok(done)
    }

    /// The first time, installs what the app could do by itself before it had
    /// plugins. Later, brings these up to date with the app.
    pub fn prepare(&self) -> Result<(), String> {
        let first = !self.dir.join("installed.json").exists();
        let known = self.state().plugins;
        for source in INCLUDED {
            let id = engine::manifest(source)?.id;
            let old = known.get(&id).is_some_and(|entry| {
                entry.url.as_deref() == Some(WITH_APP)
                    && fs::read_to_string(self.file(&id)).is_ok_and(|s| s != *source)
            });
            if first || old {
                self.install(source, Some(WITH_APP.into()))?;
            }
        }
        Ok(())
    }

    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.js"))
    }

    /// Adds a plugin, or replaces the one with its id and keeps its settings.
    pub fn install(&self, source: &str, url: Option<String>) -> Result<String, String> {
        let manifest = engine::manifest(source)?;
        self.change(|state| {
            fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
            fs::write(self.file(&manifest.id), source).map_err(|e| e.to_string())?;
            let entry = state.plugins.entry(manifest.id.clone()).or_insert(Entry {
                enabled: true,
                ..Default::default()
            });
            // A copy of what the app has follows the app.
            entry.url = if INCLUDED.contains(&source) {
                Some(WITH_APP.into())
            } else {
                url
            };
            Ok(manifest.id)
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.change(|state| {
            state
                .plugins
                .remove(id)
                .ok_or("This plugin is not installed")?;
            fs::remove_file(self.file(id)).map_err(|e| e.to_string())
        })
    }

    pub fn list(&self) -> Vec<Installed> {
        let ids: Vec<String> = self.state().plugins.into_keys().collect();
        ids.iter()
            .filter_map(|id| match self.get(id) {
                Ok((installed, _)) => Some(installed),
                Err(e) => {
                    tracing::warn!("[plugins] {id}: {e}");
                    None
                }
            })
            .collect()
    }

    /// A plugin and its source.
    pub fn get(&self, id: &str) -> Result<(Installed, String), String> {
        let entry = self
            .state()
            .plugins
            .remove(id)
            .ok_or("This plugin is not installed")?;
        let source = fs::read_to_string(self.file(id)).map_err(|e| e.to_string())?;
        let manifest = engine::manifest(&source)?;
        let mut values = Map::new();
        for setting in &manifest.settings {
            let value = entry.settings.get(&setting.key).cloned();
            let value = value.unwrap_or_else(|| setting.default.clone().into());
            values.insert(setting.key.clone(), value);
        }
        let installed = Installed {
            manifest,
            url: entry.url,
            enabled: entry.enabled,
            values,
        };
        Ok((installed, source))
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        self.change(|state| {
            let entry = state.plugins.get_mut(id);
            entry.ok_or("This plugin is not installed")?.enabled = enabled;
            Ok(())
        })
    }

    pub fn save_settings(&self, id: &str, values: Map<String, Value>) -> Result<(), String> {
        self.change(|state| {
            let entry = state.plugins.get_mut(id);
            entry.ok_or("This plugin is not installed")?.settings = values;
            Ok(())
        })
    }

    pub fn catalogs(&self) -> Vec<String> {
        self.state().catalogs
    }

    pub fn set_catalog(&self, url: &str, listed: bool) -> Result<(), String> {
        self.change(|state| {
            state.catalogs.retain(|c| c != url);
            if listed {
                state.catalogs.push(url.to_string());
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_removed_plugin_stays_away_and_an_update_keeps_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().to_string_lossy());
        store.prepare().unwrap();
        assert_eq!(store.list().len(), INCLUDED.len());
        assert_eq!(store.get("mangadex").unwrap().0.values["languages"], "en");

        let french = Map::from_iter([("languages".to_string(), json!("fr"))]);
        store.save_settings("mangadex", french).unwrap();
        store.set_enabled("mangadex", false).unwrap();
        let newer = INCLUDED[0].replace("1.0.0", "1.1.0");
        store
            .install(&newer, Some("https://x.org/m.js".into()))
            .unwrap();
        let (found, _) = store.get("mangadex").unwrap();
        assert_eq!((&*found.manifest.version, found.enabled), ("1.1.0", false));
        assert_eq!(found.values["languages"], "fr");

        // Only what came with the app follows it.
        store.prepare().unwrap();
        assert_eq!(store.get("mangadex").unwrap().0.manifest.version, "1.1.0");
        store.install(INCLUDED[0], None).unwrap();
        fs::write(
            store.file("mangadex"),
            INCLUDED[0].replace("1.0.0", "0.9.0"),
        )
        .unwrap();
        store.prepare().unwrap();
        assert_eq!(store.get("mangadex").unwrap().0.manifest.version, "1.0.0");

        store.remove("mangadex").unwrap();
        store.prepare().unwrap();
        assert!(store.list().is_empty());
        assert!(store.get("mangadex").is_err());
        assert!(store.get("../installed").is_err());
    }
}
