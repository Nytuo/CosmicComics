//! Books kept elsewhere: a shared folder of the network, Dropbox, OneDrive, or
//! a folder another app keeps up to date, such as iCloud Drive.
//!
//! Folders are shown as OPDS feeds, so that they are browsed, downloaded and
//! read like the catalogs of [`crate::services::opds_service`].

use crate::services::comic_archive::natural_cmp;
use crate::services::opds_service::{Catalog, Entry, Feed, Kind, Store};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use futures::StreamExt;
use reqwest::RequestBuilder;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smb::{
    Client, ClientConfig, ConnectionConfig, Directory, FileAccessMask, FileCreateArgs,
    FileDirectoryInformation, GetLen, ReadAt, Resource, UncPath,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// A folder with more pages of answers than this is not a folder of books.
const MOST_PAGES: usize = 50;
const SMB_CHUNK: usize = 512 * 1024;
/// Tokens are renewed a little before they end.
const MARGIN: Duration = Duration::from_secs(120);
const ONEDRIVE_SCOPE: &str = "Files.Read offline_access";

/// Short-lived tokens, by catalog.
static TOKENS: Mutex<Option<HashMap<String, (String, Instant)>>> = Mutex::new(None);

/// What a file of the network or of a cloud needs to become an entry.
struct Found {
    name: String,
    folder: bool,
    /// How to ask for it.
    link: String,
}

fn entry(found: Found) -> Option<Entry> {
    let Found { name, folder, link } = found;
    if name.starts_with('.') || name.starts_with('$') {
        return None;
    }
    if folder {
        return Some(Entry {
            title: name,
            feed: Some(link),
            ..Default::default()
        });
    }
    let (title, format) = name.rsplit_once('.')?;
    let format = format.to_lowercase();
    crate::utils::VALID_BOOK_EXTENSION
        .contains(&format.as_str())
        .then(|| Entry {
            title: title.into(),
            file: Some(link),
            format: Some(format.clone()),
            ..Default::default()
        })
}

fn feed(title: &str, found: Vec<Found>) -> Feed {
    let mut entries: Vec<Entry> = found.into_iter().filter_map(entry).collect();
    // Folders first, then "2" before "10".
    entries.sort_by(|a, b| {
        let folders = b.feed.is_some().cmp(&a.feed.is_some());
        folders.then_with(|| natural_cmp(&a.title, &b.title))
    });
    Feed {
        title: title.into(),
        entries,
        ..Default::default()
    }
}

fn last_name(path: &str) -> &str {
    let mut names = path.rsplit(['/', '\\']);
    names.find(|n| !n.is_empty()).unwrap_or_default()
}

/// The entries of a folder. Without a link, the first one.
pub async fn browse(store: &Store, catalog: &Catalog, link: Option<&str>) -> Result<Feed, String> {
    let link = link.unwrap_or_default();
    let mut feed = match catalog.kind {
        Kind::Folder => folder(catalog, link)?,
        Kind::Smb => {
            let share = Share::open(catalog).await?;
            let found = share.list(link).await;
            share.close().await;
            feed(last_name(link), found?)
        }
        Kind::Dropbox | Kind::Onedrive => Cloud::new(None)?.list(store, catalog, link).await?,
        Kind::Opds => return Err("This is not a folder".into()),
    };
    for entry in &mut feed.entries {
        if let (None, Some(file)) = (&entry.path, &entry.file) {
            let kept = store.kept(&catalog.id, file);
            entry.path = kept.map(|p| p.to_string_lossy().to_string());
        }
    }
    Ok(feed)
}

/// Writes a file of the catalog into `out`.
pub async fn fetch(
    store: &Store,
    catalog: &Catalog,
    file: &str,
    out: &mut tokio::fs::File,
    on_progress: impl Fn(u64, Option<u64>),
) -> Result<(), String> {
    match catalog.kind {
        Kind::Smb => {
            let share = Share::open(catalog).await?;
            let done = share.fetch(file, out, on_progress).await;
            share.close().await;
            done
        }
        Kind::Dropbox | Kind::Onedrive => {
            let cloud = Cloud::new(None)?;
            let mut answer = cloud.file(store, catalog, file).await?;
            let total = answer.content_length();
            let mut written = 0;
            while let Some(chunk) = answer.chunk().await.map_err(|e| e.to_string())? {
                out.write_all(&chunk).await.map_err(|e| e.to_string())?;
                written += chunk.len() as u64;
                on_progress(written, total);
            }
            Ok(())
        }
        Kind::Folder | Kind::Opds => Err("This is not downloaded".into()),
    }
}

// --- A folder of this device ---

/// Where iCloud Drive keeps its files on this computer.
pub fn icloud() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let place = if cfg!(target_os = "macos") {
        "Library/Mobile Documents/com~apple~CloudDocs"
    } else if cfg!(target_os = "windows") {
        "iCloudDrive"
    } else {
        return None;
    };
    Some(Path::new(&home).join(place)).filter(|p| p.is_dir())
}

/// Its books are read where they are: the other app fetches them when needed.
fn folder(catalog: &Catalog, link: &str) -> Result<Feed, String> {
    let gone = |_| "This folder cannot be read".to_string();
    let root = Path::new(&catalog.url).canonicalize().map_err(gone)?;
    let path = root.join(link).canonicalize().map_err(gone)?;
    if !path.starts_with(&root) {
        return Err("This is outside of the folder".into());
    }
    let mut found = Vec::new();
    for file in std::fs::read_dir(&path).map_err(gone)?.flatten() {
        let Ok(inside) = file.path().strip_prefix(&root).map(Path::to_path_buf) else {
            continue;
        };
        found.push(Found {
            name: file.file_name().to_string_lossy().to_string(),
            folder: file.path().is_dir(),
            link: inside.to_string_lossy().to_string(),
        });
    }
    let mut feed = feed(last_name(link), found);
    for entry in &mut feed.entries {
        let file = entry.file.as_ref().map(|f| root.join(f));
        entry.path = file.map(|p| p.to_string_lossy().to_string());
    }
    Ok(feed)
}

// --- A shared folder of the network ---

/// `smb://server/share/folder` or `\\server\share\folder`, as the server, the
/// share and the folder in it.
pub fn share_of(address: &str) -> Result<(String, String, String), String> {
    let address = address.trim().replace('\\', "/");
    let address = match address.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("smb") => rest.to_string(),
        Some(_) => return Err("The address must look like smb://server/share".into()),
        None => address,
    };
    let mut parts = address.split('/').filter(|p| !p.is_empty());
    let (Some(server), Some(share)) = (parts.next(), parts.next()) else {
        return Err("The address must look like smb://server/share".into());
    };
    let rest: Vec<&str> = parts.collect();
    if rest.contains(&"..") {
        return Err("The address must look like smb://server/share".into());
    }
    Ok((server.into(), share.into(), rest.join("\\")))
}

fn smb_error(e: smb::Error) -> String {
    use smb::Status;
    let status = match &e {
        smb::Error::UnexpectedMessageStatus(status)
        | smb::Error::ReceivedErrorMessage(status, _) => *status,
        smb::Error::TransportError(_) => return format!("The server cannot be reached: {e}"),
        _ => return format!("The server cannot be read: {e}"),
    };
    match status {
        s if s == Status::LogonFailure as u32 => "The user name or password is not right".into(),
        s if s == Status::AccessDenied as u32 => "This account may not read this folder".into(),
        s if s == Status::BadNetworkName as u32 => "There is no such share on this server".into(),
        _ => format!("The server cannot be read: {e}"),
    }
}

struct Share {
    client: Client,
    root: UncPath,
    folder: String,
}

impl Share {
    async fn open(catalog: &Catalog) -> Result<Self, String> {
        let (server, share, folder) = share_of(&catalog.url)?;
        let root = UncPath::from_str(&format!(r"\\{server}\{share}")).map_err(smb_error)?;
        let guest = catalog.username.is_empty();
        let client = Client::new(ClientConfig {
            connection: ConnectionConfig {
                timeout: Some(Duration::from_secs(15)),
                // Guests have no key to sign with.
                allow_unsigned_guest_access: guest,
                ..Default::default()
            },
            ..Default::default()
        });
        let user = if guest { "Guest" } else { &catalog.username };
        client
            .share_connect(&root, user, catalog.password.clone())
            .await
            .map_err(smb_error)?;
        Ok(Self {
            client,
            root,
            folder,
        })
    }

    /// Says goodbye. What was read is read, whatever the answer.
    async fn close(&self) {
        let _ = tokio::time::timeout(Duration::from_secs(3), self.client.close()).await;
    }

    async fn at(&self, link: &str) -> Result<Resource, String> {
        if link.split(['\\', '/']).any(|part| part == "..") {
            return Err("This is outside of the folder".into());
        }
        let inside: Vec<&str> = [self.folder.as_str(), link]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect();
        let path = self.root.clone().with_path(&inside.join("\\"));
        let read = FileAccessMask::new().with_generic_read(true);
        let args = FileCreateArgs::make_open_existing(read);
        let opened = self.client.create_file(&path, &args).await;
        opened.map_err(smb_error)
    }

    async fn list(&self, link: &str) -> Result<Vec<Found>, String> {
        let Resource::Directory(directory) = self.at(link).await? else {
            return Err("This is not a folder".into());
        };
        let directory = Arc::new(directory);
        let mut found = Vec::new();
        {
            let mut files = Directory::query::<FileDirectoryInformation>(&directory, "*")
                .await
                .map_err(smb_error)?;
            while let Some(file) = files.next().await {
                let file = file.map_err(smb_error)?;
                let name = file.file_name.to_string();
                let link = match link {
                    "" => name.clone(),
                    _ => format!("{link}\\{name}"),
                };
                found.push(Found {
                    folder: file.file_attributes.directory(),
                    name,
                    link,
                });
            }
        }
        let _ = directory.close().await;
        Ok(found)
    }

    async fn fetch(
        &self,
        link: &str,
        out: &mut tokio::fs::File,
        on_progress: impl Fn(u64, Option<u64>),
    ) -> Result<(), String> {
        let Resource::File(file) = self.at(link).await? else {
            return Err("This is not a file".into());
        };
        let total = file.get_len().await.map_err(smb_error)?;
        let mut chunk = vec![0; SMB_CHUNK];
        let mut written = 0;
        while written < total {
            let read = file.read_at(&mut chunk, written).await.map_err(smb_error)?;
            if read == 0 {
                return Err("The file ended too early".into());
            }
            out.write_all(&chunk[..read])
                .await
                .map_err(|e| e.to_string())?;
            written += read as u64;
            on_progress(written, Some(total));
        }
        let _ = file.close().await;
        Ok(())
    }
}

// --- Dropbox and OneDrive ---

/// What the reader has to do to let the app in.
#[derive(Debug, Serialize)]
pub struct SignIn {
    pub page: String,
    /// To type on the page. Without one, the page gives a code to paste here.
    pub code: Option<String>,
    /// To give back once it is done.
    pub secret: String,
}

struct Cloud {
    http: reqwest::Client,
    /// Stands for every service, in tests.
    only: Option<String>,
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// JSON for a header, where only plain letters may go.
fn header_json(value: &Value) -> String {
    let mut out = String::new();
    for unit in value.to_string().encode_utf16() {
        match char::from_u32(unit.into()) {
            Some(c) if (' '..='~').contains(&c) => out.push(c),
            _ => out.push_str(&format!("\\u{unit:04x}")),
        }
    }
    out
}

impl Cloud {
    fn new(only: Option<String>) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(60))
            .user_agent("CosmicComics")
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { http, only })
    }

    fn base<'a>(&'a self, address: &'a str) -> &'a str {
        self.only.as_deref().unwrap_or(address)
    }

    async fn ask(&self, request: RequestBuilder) -> Result<reqwest::Response, String> {
        let answer = request.send().await;
        let answer =
            answer.map_err(|e| format!("The service cannot be reached: {}", e.without_url()))?;
        let status = answer.status();
        if status.is_success() {
            return Ok(answer);
        }
        let said: Value = answer.json().await.unwrap_or_default();
        let reason = [
            &said["error_summary"],
            &said["error"]["message"],
            &said["error_description"],
            &said["error"],
        ];
        let reason = reason.into_iter().find_map(Value::as_str);
        Err(match (status.as_u16(), reason) {
            (401, _) => "The service no longer accepts this connection. Add it again.".into(),
            (_, Some(reason)) => format!("The service answered: {reason}"),
            _ => format!("The service answered with error {status}"),
        })
    }

    async fn json(&self, request: RequestBuilder) -> Result<Value, String> {
        let answer = self.ask(request).await?;
        answer.json().await.map_err(|e| e.to_string())
    }

    fn token_page(&self, kind: Kind) -> String {
        match kind {
            Kind::Dropbox => {
                let base = self.base("https://api.dropboxapi.com");
                format!("{base}/oauth2/token")
            }
            _ => format!(
                "{}/common/oauth2/v2.0/token",
                self.base("https://login.microsoftonline.com")
            ),
        }
    }

    async fn begin(&self, kind: Kind, client: &str) -> Result<SignIn, String> {
        if client.is_empty() {
            return Err("A client ID is needed".into());
        }
        if kind == Kind::Dropbox {
            let secret: String = (0..8)
                .map(|_| format!("{:08x}", rand::random::<u32>()))
                .collect();
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&secret));
            let page = format!(
                "https://www.dropbox.com/oauth2/authorize?client_id={}&response_type=code\
                 &code_challenge={challenge}&code_challenge_method=S256&token_access_type=offline",
                urlencoding::encode(client)
            );
            return Ok(SignIn {
                page,
                code: None,
                secret,
            });
        }
        let base = self.base("https://login.microsoftonline.com");
        let form = [("client_id", client), ("scope", ONEDRIVE_SCOPE)];
        let address = format!("{base}/common/oauth2/v2.0/devicecode");
        let said = self.json(self.http.post(address).form(&form)).await?;
        Ok(SignIn {
            page: text(&said["verification_uri"]),
            code: Some(text(&said["user_code"])),
            secret: text(&said["device_code"]),
        })
    }

    /// Trades what the reader brought back for tokens. OneDrive is asked again
    /// until the reader has typed the code on its page.
    async fn sign_in(
        &self,
        kind: Kind,
        client: &str,
        secret: &str,
        code: &str,
    ) -> Result<Value, String> {
        let page = self.token_page(kind);
        if kind == Kind::Dropbox {
            let form = [
                ("grant_type", "authorization_code"),
                ("client_id", client),
                ("code_verifier", secret),
                ("code", code.trim()),
            ];
            return self.json(self.http.post(page).form(&form)).await;
        }
        let form = [
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", client),
            ("device_code", secret),
        ];
        let mut pause = Duration::from_secs(if self.only.is_some() { 0 } else { 5 });
        // The code ends after a quarter of an hour.
        for _ in 0..180 {
            tokio::time::sleep(pause).await;
            let answer = self.http.post(&page).form(&form).send().await;
            // Phones lose their network when one goes to the browser.
            let Ok(answer) = answer else { continue };
            let done = answer.status().is_success();
            let said: Value = answer.json().await.unwrap_or_default();
            match said["error"].as_str() {
                None if done => return Ok(said),
                Some("authorization_pending") => {}
                Some("slow_down") => pause += Duration::from_secs(5),
                Some("authorization_declined") => return Err("The access was refused".into()),
                _ => break,
            }
        }
        Err("The code is no longer valid. Try again.".into())
    }

    async fn token(&self, store: &Store, catalog: &Catalog) -> Result<String, String> {
        // One at a time: a token that was used to get another one stops working.
        static RENEWING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _guard = RENEWING.lock().await;
        let known = || {
            let tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
            let (token, end) = tokens.as_ref()?.get(&catalog.id)?;
            (Instant::now() < *end).then(|| token.clone())
        };
        if let Some(token) = known() {
            return Ok(token);
        }
        let mut catalog = store.get(&catalog.id)?;
        let mut form = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", catalog.password.as_str()),
            ("client_id", catalog.client.as_str()),
        ];
        if catalog.kind == Kind::Onedrive {
            form.push(("scope", ONEDRIVE_SCOPE));
        }
        let page = self.token_page(catalog.kind);
        let said = self.json(self.http.post(page).form(&form)).await?;
        if let Some(next) = said["refresh_token"].as_str() {
            catalog.password = next.into();
            store.save(catalog.clone())?;
        }
        remember(&catalog.id, &said);
        Ok(text(&said["access_token"]))
    }

    async fn list(&self, store: &Store, catalog: &Catalog, link: &str) -> Result<Feed, String> {
        let token = self.token(store, catalog).await?;
        let mut found = Vec::new();
        if catalog.kind == Kind::Dropbox {
            let base = self.base("https://api.dropboxapi.com").to_string();
            let mut address = format!("{base}/2/files/list_folder");
            let mut body = json!({ "path": link, "limit": 2000 });
            for _ in 0..MOST_PAGES {
                let request = self.http.post(&address).bearer_auth(&token).json(&body);
                let said = self.json(request).await?;
                for file in said["entries"].as_array().into_iter().flatten() {
                    found.push(Found {
                        name: text(&file["name"]),
                        folder: file[".tag"] == "folder",
                        link: text(&file["path_lower"]),
                    });
                }
                if said["has_more"] != true {
                    break;
                }
                address = format!("{base}/2/files/list_folder/continue");
                body = json!({ "cursor": said["cursor"] });
            }
            return Ok(feed(last_name(link), found));
        }
        let base = self.base("https://graph.microsoft.com/v1.0").to_string();
        let place = match link {
            "" => "root".to_string(),
            id => format!("items/{}", urlencoding::encode(id)),
        };
        let mut address = format!("{base}/me/drive/{place}/children?$top=200");
        for _ in 0..MOST_PAGES {
            let said = self
                .json(self.http.get(&address).bearer_auth(&token))
                .await?;
            for file in said["value"].as_array().into_iter().flatten() {
                found.push(Found {
                    name: text(&file["name"]),
                    folder: file["folder"].is_object(),
                    link: text(&file["id"]),
                });
            }
            match said["@odata.nextLink"].as_str() {
                // The token goes nowhere else.
                Some(next) if next.starts_with(&base) => address = next.into(),
                _ => break,
            }
        }
        Ok(feed("", found))
    }

    async fn file(
        &self,
        store: &Store,
        catalog: &Catalog,
        file: &str,
    ) -> Result<reqwest::Response, String> {
        let token = self.token(store, catalog).await?;
        let request = if catalog.kind == Kind::Dropbox {
            let base = self.base("https://content.dropboxapi.com");
            let wanted = header_json(&json!({ "path": file }));
            let request = self.http.post(format!("{base}/2/files/download"));
            request.header("Dropbox-API-Arg", wanted)
        } else {
            // Sends to another host, to which the token does not follow.
            let base = self.base("https://graph.microsoft.com/v1.0");
            let id = urlencoding::encode(file);
            self.http.get(format!("{base}/me/drive/items/{id}/content"))
        };
        self.ask(request.bearer_auth(token)).await
    }

    async fn connect(
        &self,
        kind: Kind,
        client: &str,
        secret: &str,
        code: &str,
    ) -> Result<Catalog, String> {
        let said = self.sign_in(kind, client, secret, code).await?;
        let id = format!("{:016x}", rand::random::<u64>());
        let refresh = text(&said["refresh_token"]);
        if refresh.is_empty() {
            return Err("The service did not give a lasting access".into());
        }
        remember(&id, &said);
        let mut catalog = Catalog {
            id,
            kind,
            name: if kind == Kind::Dropbox {
                "Dropbox"
            } else {
                "OneDrive"
            }
            .into(),
            url: String::new(),
            username: String::new(),
            password: refresh,
            client: client.into(),
        };
        if kind == Kind::Dropbox {
            let base = self.base("https://api.dropboxapi.com");
            let request = self
                .http
                .post(format!("{base}/2/users/get_current_account"))
                .bearer_auth(text(&said["access_token"]));
            // Only a name to show: books can be read without it.
            if let Ok(who) = self.json(request).await {
                catalog.username = text(&who["name"]["display_name"]);
            }
        }
        Ok(catalog)
    }
}

fn remember(id: &str, said: &Value) {
    let lasts = Duration::from_secs(said["expires_in"].as_u64().unwrap_or(3600));
    let end = Instant::now() + lasts.saturating_sub(MARGIN);
    let mut tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    let token = (text(&said["access_token"]), end);
    tokens
        .get_or_insert_with(HashMap::new)
        .insert(id.into(), token);
}

pub async fn begin(kind: Kind, client: &str) -> Result<SignIn, String> {
    Cloud::new(None)?.begin(kind, client.trim()).await
}

/// The account that was signed in to, to be saved.
pub async fn connect(
    kind: Kind,
    client: &str,
    secret: &str,
    code: &str,
) -> Result<Catalog, String> {
    let cloud = Cloud::new(None)?;
    cloud.connect(kind, client.trim(), secret, code).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_string_contains, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn catalog(kind: Kind, url: &str) -> Catalog {
        Catalog {
            id: format!("test-{:x}", rand::random::<u64>()),
            kind,
            name: "Books".into(),
            url: url.into(),
            username: String::new(),
            password: "old".into(),
            client: "app".into(),
        }
    }

    fn titles(feed: &Feed) -> Vec<&str> {
        feed.entries.iter().map(|e| e.title.as_str()).collect()
    }

    #[test]
    fn addresses_of_shares_are_understood() {
        let nas = |folder: &str| Ok(("nas".to_string(), "Comics".to_string(), folder.to_string()));
        assert_eq!(share_of("smb://nas/Comics"), nas(""));
        assert_eq!(share_of(r"\\nas\Comics\Manga\A"), nas(r"Manga\A"));
        assert_eq!(share_of("nas/Comics/"), nas(""));
        for wrong in ["nas", "https://nas/Comics", "smb://nas/Comics/../x"] {
            assert!(share_of(wrong).is_err(), "{wrong}");
        }
    }

    #[tokio::test]
    async fn a_folder_is_read_where_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let books = dir.path().join("books");
        std::fs::create_dir_all(books.join("Saga")).unwrap();
        for name in ["Vol 10.cbz", "Vol 2.CBZ", "notes.txt", ".hidden.cbz"] {
            std::fs::write(books.join(name), "x").unwrap();
        }
        let store = Store::new(&dir.path().to_string_lossy());
        let catalog = catalog(Kind::Folder, &books.to_string_lossy());
        let first = browse(&store, &catalog, None).await.unwrap();
        assert_eq!(titles(&first), ["Saga", "Vol 2", "Vol 10"]);
        assert!(Path::new(first.entries[1].path.as_ref().unwrap()).is_file());
        assert!(browse(&store, &catalog, Some("..")).await.is_err());
    }

    #[tokio::test]
    async fn dropbox_is_read_page_after_page() {
        let web = MockServer::start().await;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().to_string_lossy());
        let catalog = catalog(Kind::Dropbox, "");
        store.save(catalog.clone()).unwrap();
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        // Asked for once: the second folder uses the same token.
        Mock::given(path("/oauth2/token"))
            .and(body_string_contains("refresh_token=old"))
            .respond_with(ok(json!({ "access_token": "now", "expires_in": 14400 })))
            .expect(1)
            .mount(&web)
            .await;
        Mock::given(path("/2/files/list_folder"))
            .and(header("authorization", "Bearer now"))
            .respond_with(ok(json!({ "cursor": "c", "has_more": true, "entries": [
                { ".tag": "file", "name": "B 2.cbz", "path_lower": "/b 2.cbz" }] })))
            .mount(&web)
            .await;
        Mock::given(path("/2/files/list_folder/continue"))
            .respond_with(ok(json!({ "cursor": "c", "has_more": false, "entries": [
                { ".tag": "folder", "name": "A", "path_lower": "/a" }] })))
            .mount(&web)
            .await;
        Mock::given(path("/2/files/download"))
            .and(header("dropbox-api-arg", r#"{"path":"/\u00e9.cbz"}"#))
            .respond_with(ResponseTemplate::new(200).set_body_string("book"))
            .mount(&web)
            .await;
        let cloud = Cloud::new(Some(web.uri())).unwrap();
        let first = cloud.list(&store, &catalog, "").await.unwrap();
        assert_eq!(titles(&first), ["A", "B 2"]);
        assert_eq!(first.entries[0].feed.as_deref(), Some("/a"));
        let book = cloud.file(&store, &catalog, "/é.cbz").await.unwrap();
        assert_eq!(book.text().await.unwrap(), "book");
    }

    #[tokio::test]
    async fn onedrive_waits_for_the_code_and_keeps_new_tokens() {
        let web = MockServer::start().await;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().to_string_lossy());
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        let tokens = "/common/oauth2/v2.0/token";
        Mock::given(path(tokens))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_json(json!({ "error": "authorization_pending" })),
            )
            .up_to_n_times(2)
            .with_priority(1)
            .mount(&web)
            .await;
        Mock::given(path(tokens))
            .and(body_string_contains("device_code=dev"))
            // Already over, so that it is renewed.
            .respond_with(ok(
                json!({ "access_token": "a", "refresh_token": "r1", "expires_in": 1 }),
            ))
            .mount(&web)
            .await;
        Mock::given(path(tokens))
            .and(body_string_contains("refresh_token=r1"))
            .respond_with(ok(
                json!({ "access_token": "b", "refresh_token": "r2", "expires_in": 3600 }),
            ))
            .expect(1)
            .mount(&web)
            .await;
        Mock::given(method("GET"))
            .and(path("/me/drive/items/F%211/children"))
            .and(header("authorization", "Bearer b"))
            .respond_with(ok(json!({ "value": [
                { "id": "X", "name": "One.epub", "file": {} }, { "id": "Y", "name": "Two", "folder": {} }] })))
            .mount(&web)
            .await;
        let cloud = Cloud::new(Some(web.uri())).unwrap();
        let catalog = cloud
            .connect(Kind::Onedrive, "app", "dev", "")
            .await
            .unwrap();
        store.save(catalog.clone()).unwrap();
        let folder = cloud.list(&store, &catalog, "F!1").await.unwrap();
        assert_eq!(titles(&folder), ["Two", "One"]);
        assert_eq!(store.get(&catalog.id).unwrap().password, "r2");
    }
}
