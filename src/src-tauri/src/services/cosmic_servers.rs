//! The Cosmic Comics servers this app is signed in to.

use cosmic_client::ServerClient;
use cosmic_protocol::account::User;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// Server ids end up inside item ids and paths, see `cosmic_protocol::scope`.
fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id != cosmic_protocol::path::SELF
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CosmicServer {
    pub id: String,
    pub name: String,
    pub url: String,
    pub version: String,
    pub user: User,
    pub token: String,
    #[serde(default)]
    pub allow_insecure: bool,
}

/// What the screens may know: everything but the token.
#[derive(Clone, Serialize)]
pub struct CosmicServerInfo {
    pub id: String,
    pub name: String,
    pub url: String,
    pub version: String,
    pub user: User,
    pub allow_insecure: bool,
}

impl From<&CosmicServer> for CosmicServerInfo {
    fn from(s: &CosmicServer) -> Self {
        Self {
            id: s.id.clone(),
            name: s.name.clone(),
            url: s.url.clone(),
            version: s.version.clone(),
            user: s.user.clone(),
            allow_insecure: s.allow_insecure,
        }
    }
}

impl CosmicServer {
    pub fn client(&self) -> ServerClient {
        ServerClient::new(
            http(self.allow_insecure),
            &self.url,
            Some(self.token.clone()),
        )
    }
}

/// Shared so that connections stay open between the pages of a book.
pub fn http(allow_insecure: bool) -> reqwest::Client {
    fn build(insecure: bool) -> reqwest::Client {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .read_timeout(Duration::from_secs(60))
            .danger_accept_invalid_certs(insecure)
            .build()
            .expect("HTTP client")
    }
    static STRICT: Lazy<reqwest::Client> = Lazy::new(|| build(false));
    static INSECURE: Lazy<reqwest::Client> = Lazy::new(|| build(true));
    if allow_insecure {
        INSECURE.clone()
    } else {
        STRICT.clone()
    }
}

/// `cosmic/servers.json`, readable by the current user only.
pub struct CosmicStore {
    file: PathBuf,
}

static LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

impl CosmicStore {
    pub fn new(base_path: &str) -> Self {
        Self {
            file: PathBuf::from(base_path).join("cosmic").join("servers.json"),
        }
    }

    pub fn servers(&self) -> Vec<CosmicServer> {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.read()
    }

    pub fn get(&self, id: &str) -> Option<CosmicServer> {
        self.servers().into_iter().find(|s| s.id == id)
    }

    pub fn upsert(&self, server: CosmicServer) -> std::io::Result<()> {
        if !is_valid_id(&server.id) {
            return Err(std::io::Error::other(
                "The server sent an unusable identifier",
            ));
        }
        self.change(
            |servers| match servers.iter_mut().find(|s| s.id == server.id) {
                Some(existing) => *existing = server,
                None => servers.push(server),
            },
        )
    }

    pub fn remove(&self, id: &str) -> std::io::Result<()> {
        self.change(|servers| servers.retain(|s| s.id != id))
    }

    fn change(&self, edit: impl FnOnce(&mut Vec<CosmicServer>)) -> std::io::Result<()> {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut servers = self.read();
        edit(&mut servers);
        self.write(&servers)
    }

    fn read(&self) -> Vec<CosmicServer> {
        std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    fn write(&self, servers: &[CosmicServer]) -> std::io::Result<()> {
        use std::io::Write;
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.file.with_extension("json.tmp");
        let _ = std::fs::remove_file(&tmp);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .open(&tmp)?
            .write_all(&serde_json::to_vec_pretty(servers)?)?;
        std::fs::rename(&tmp, &self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(id: &str, name: &str) -> CosmicServer {
        CosmicServer {
            id: id.into(),
            name: name.into(),
            url: "http://books.local:5577".into(),
            version: "3.0.0".into(),
            user: User {
                id: "u1".into(),
                name: "ada".into(),
                role: Default::default(),
                can_edit: false,
                libraries: None,
                created_at: String::new(),
            },
            token: "secret-token".into(),
            allow_insecure: false,
        }
    }

    #[test]
    fn servers_are_kept_privately_and_replaced_by_id() {
        let dir = tempfile::tempdir().unwrap();
        let store = CosmicStore::new(dir.path().to_str().unwrap());
        assert!(store.servers().is_empty());
        store.upsert(server("a1", "Home")).unwrap();
        store.upsert(server("b2", "Work")).unwrap();
        store.upsert(server("a1", "Renamed")).unwrap();
        assert_eq!(store.servers().len(), 2);
        assert_eq!(store.get("a1").unwrap().name, "Renamed");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&store.file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        store.remove("a1").unwrap();
        assert!(store.get("a1").is_none());
    }

    #[test]
    fn the_token_never_reaches_the_screens() {
        let info = serde_json::to_string(&CosmicServerInfo::from(&server("a1", "Home"))).unwrap();
        assert!(!info.contains("secret-token"));
    }

    #[test]
    fn ids_that_would_break_paths_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = CosmicStore::new(dir.path().to_str().unwrap());
        for id in ["", "self", "a/b", "a@b", ".."] {
            assert!(store.upsert(server(id, "Bad")).is_err(), "{id}");
        }
    }
}
