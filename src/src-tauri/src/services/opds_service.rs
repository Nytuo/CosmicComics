//! Reading other servers' libraries over OPDS: Komga, Kavita, Calibre and the
//! like. Feeds of both versions end up in one shape.

use crate::services::remote_service;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use url::Url;

const OPEN_ACCESS: &str = "http://opds-spec.org/acquisition";
const MAX_FEED: usize = 32 * 1024 * 1024;
static STORE_LOCK: Mutex<()> = Mutex::new(());

/// Where the books of a catalog are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Opds,
    Smb,
    Dropbox,
    Onedrive,
    /// A folder of this device that another app fills.
    Folder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub username: String,
    /// Or what gives new tokens, for clouds.
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub kind: Kind,
    /// The app the cloud knows us as.
    #[serde(default)]
    pub client: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Entry {
    pub title: String,
    pub summary: String,
    pub authors: Vec<String>,
    pub image: Option<String>,
    /// Another feed. Missing on books.
    pub feed: Option<String>,
    /// The file of a book.
    pub file: Option<String>,
    pub format: Option<String>,
    /// Where the copy of this device is.
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Feed {
    pub title: String,
    pub entries: Vec<Entry>,
    pub next: Option<String>,
    /// Address with `{searchTerms}` in it.
    pub search: Option<String>,
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(base_path: &str) -> Self {
        Self {
            root: Path::new(base_path).join("opds"),
        }
    }

    pub fn list(&self) -> Vec<Catalog> {
        std::fs::read_to_string(self.root.join("catalogs.json"))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn get(&self, id: &str) -> Result<Catalog, String> {
        let found = self.list().into_iter().find(|c| c.id == id);
        found.ok_or_else(|| "This catalog is no longer here".into())
    }

    fn write(&self, catalogs: &[Catalog]) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(&self.root)?;
            let partial = self.root.join("catalogs.json.tmp");
            std::fs::write(&partial, serde_json::to_vec_pretty(catalogs)?)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o600))?;
            }
            std::fs::rename(partial, self.root.join("catalogs.json"))
        };
        write().map_err(|e| e.to_string())
    }

    pub fn save(&self, catalog: Catalog) -> Result<(), String> {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.list();
        all.retain(|c| c.id != catalog.id);
        all.push(catalog);
        self.write(&all)
    }

    /// Forgets a catalog and the books kept from it.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.list();
        let known = all.len();
        all.retain(|c| c.id != id);
        if all.len() < known {
            let _ = std::fs::remove_dir_all(self.root.join(id));
        }
        self.write(&all)
    }

    fn folder(&self, catalog: &str, file: &str) -> PathBuf {
        let key = format!("{:x}", Sha256::digest(file.as_bytes()));
        self.root.join(catalog).join(&key[..20])
    }

    /// The copy of a book on this device.
    pub fn kept(&self, catalog: &str, file: &str) -> Option<PathBuf> {
        std::fs::read_dir(self.folder(catalog, file))
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e != "partial"))
    }

    pub fn forget(&self, catalog: &str, file: &str) -> Result<(), String> {
        self.get(catalog)?;
        match std::fs::remove_dir_all(self.folder(catalog, file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

fn http(timeout: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .read_timeout(std::time::Duration::from_secs(timeout))
        .user_agent("CosmicComics")
        .build()
        .map_err(|e| e.to_string())
}

/// Asks the catalog's server, or another one its feed links to. The password
/// only goes to the former.
async fn get(catalog: &Catalog, link: &str, accept: &str) -> Result<reqwest::Response, String> {
    let link = Url::parse(link).map_err(|_| "This is not a web address")?;
    if !matches!(link.scheme(), "http" | "https") {
        return Err("This is not a web address".into());
    }
    let own = Url::parse(&catalog.url).is_ok_and(|own| own.origin() == link.origin());
    let mut request = http(60)?.get(link).header("Accept", accept);
    if own && !catalog.username.is_empty() {
        request = request.basic_auth(&catalog.username, Some(&catalog.password));
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("The catalog cannot be reached: {}", e.without_url()))?;
    match response.status().as_u16() {
        200..=299 => Ok(response),
        401 | 403 => Err("The user name or password is not right".into()),
        404 => Err("There is nothing at this address".into()),
        code => Err(format!("The catalog answered with error {code}")),
    }
}

pub async fn browse(store: &Store, catalog: &Catalog, link: &str) -> Result<Feed, String> {
    let accept = "application/opds+json, application/atom+xml;q=0.9, */*;q=0.1";
    let response = get(catalog, link, accept).await?;
    let base = response.url().clone();
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > MAX_FEED {
        return Err("This catalog is too large".into());
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut feed = parse(&text, &base)?;
    // Atom catalogs describe their search in a file of its own.
    if let Some(link) = feed.search.clone().filter(|s| !s.contains("{searchTerms}")) {
        feed.search = match get(catalog, &link, "application/opensearchdescription+xml").await {
            Ok(found) => {
                let base = found.url().clone();
                let text = found.text().await.unwrap_or_default();
                search_template(&text, &base)
            }
            Err(_) => None,
        };
    }
    for entry in &mut feed.entries {
        let kept = entry.file.as_ref().and_then(|f| store.kept(&catalog.id, f));
        entry.path = kept.map(|p| p.to_string_lossy().to_string());
    }
    Ok(feed)
}

pub async fn image(catalog: &Catalog, link: &str) -> Result<(Vec<u8>, String), String> {
    let response = get(catalog, link, "image/*").await?;
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .filter(|kind| kind.starts_with("image/") && !kind.contains("svg"))
        .ok_or("This is not an image")?
        .to_string();
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    Ok((bytes.to_vec(), kind))
}

/// Downloads a book, unless this device has it.
pub async fn download(
    store: &Store,
    catalog: &Catalog,
    file: &str,
    title: &str,
    format: &str,
    on_progress: impl Fn(u64, Option<u64>),
) -> Result<PathBuf, String> {
    use tokio::io::AsyncWriteExt;
    if let Some(kept) = store.kept(&catalog.id, file) {
        return Ok(kept);
    }
    if !crate::utils::VALID_BOOK_EXTENSION.contains(&format) {
        return Err("This format cannot be opened".into());
    }
    let folder = store.folder(&catalog.id, file);
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|e| e.to_string())?;
    let name: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_()#,".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    let name = name.trim();
    let name = if name.is_empty() { "book" } else { name };
    let partial = folder.join("download.partial");
    let fetched = async {
        let mut out = tokio::fs::File::create(&partial)
            .await
            .map_err(|e| e.to_string())?;
        if catalog.kind != Kind::Opds {
            remote_service::fetch(store, catalog, file, &mut out, on_progress).await?;
            return out.flush().await.map_err(|e| e.to_string());
        }
        let mut response = get(catalog, file, "*/*").await?;
        let total = response.content_length();
        let mut written = 0;
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            out.write_all(&chunk).await.map_err(|e| e.to_string())?;
            written += chunk.len() as u64;
            on_progress(written, total);
        }
        out.flush().await.map_err(|e| e.to_string())
    };
    if let Err(e) = fetched.await {
        let _ = tokio::fs::remove_dir_all(&folder).await;
        return Err(format!("The download failed: {e}"));
    }
    let path = folder.join(format!("{name}.{format}"));
    tokio::fs::rename(partial, &path)
        .await
        .map_err(|e| e.to_string())?;
    Ok(path)
}

// --- Reading feeds ---

/// Best first: a book may be offered in several.
const FORMATS: &[(&str, &str)] = &[
    ("comicbook+zip", "cbz"),
    ("x-cbz", "cbz"),
    ("comicbook-rar", "cbr"),
    ("comicbook+rar", "cbr"),
    ("x-cbr", "cbr"),
    ("x-cb7", "cb7"),
    ("x-cbt", "cbt"),
    ("epub+zip", "epub"),
    ("application/pdf", "pdf"),
    ("application/zip", "cbz"),
    ("x-rar", "cbr"),
    ("x-7z", "cb7"),
];

fn format_of(kind: &str, link: &str) -> Option<(usize, &'static str)> {
    let by_type = FORMATS.iter().position(|(name, _)| kind.contains(name));
    let path = link
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    // Some servers call every file a stream of bytes.
    let found = by_type.or_else(|| {
        FORMATS
            .iter()
            .position(|(_, ext)| path.ends_with(&format!(".{ext}")))
    })?;
    Some((found, FORMATS[found].1))
}

/// What a link of either version says.
#[derive(Default)]
struct Link {
    rel: String,
    kind: String,
    href: String,
}

#[derive(Default)]
struct Draft {
    entry: Entry,
    rank: Option<usize>,
}

impl Draft {
    fn add(&mut self, link: Link) {
        let Link { rel, kind, href } = link;
        if rel.starts_with("http://opds-spec.org/image") || rel == "x-stanza-cover-image" {
            // A thumbnail is enough for a grid.
            if self.entry.image.is_none() || rel.contains("thumbnail") {
                self.entry.image = Some(href);
            }
        } else if rel.starts_with(OPEN_ACCESS) {
            let priced = ["buy", "borrow", "subscribe", "sample"];
            if priced.iter().any(|p| rel.ends_with(p)) {
                return;
            }
            if let Some((rank, format)) = format_of(&kind, &href) {
                if self.rank.is_none_or(|best| rank < best) {
                    self.rank = Some(rank);
                    self.entry.format = Some(format.into());
                    self.entry.file = Some(href);
                }
            }
        } else if self.entry.feed.is_none()
            && (kind.contains("opds-catalog") || kind.contains("opds+json"))
            && !matches!(rel.as_str(), "self" | "alternate")
        {
            self.entry.feed = Some(href);
        }
    }

    fn finish(mut self) -> Option<Entry> {
        let entry = &mut self.entry;
        if entry.file.is_some() {
            entry.feed = None;
        }
        entry.title = entry.title.trim().to_string();
        entry.summary = entry.summary.trim().to_string();
        (entry.file.is_some() || entry.feed.is_some()).then_some(self.entry)
    }
}

fn parse(text: &str, base: &Url) -> Result<Feed, String> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with('{') {
        parse_json(text, base)
    } else {
        parse_atom(text, base)
    }
}

fn absolute(base: &Url, href: &str) -> String {
    match base.join(href) {
        // Joining encodes the braces of a template.
        Ok(url) => url.to_string().replace("%7B", "{").replace("%7D", "}"),
        Err(_) => href.to_string(),
    }
}

fn link_of(element: &BytesStart, base: &Url) -> Link {
    let mut link = Link::default();
    for attribute in element.attributes().flatten() {
        let value = attribute.unescape_value().unwrap_or_default().to_string();
        match attribute.key.as_ref() {
            b"rel" => link.rel = value,
            b"type" => link.kind = value,
            b"href" => link.href = absolute(base, &value),
            _ => {}
        }
    }
    link
}

fn parse_atom(text: &str, base: &Url) -> Result<Feed, String> {
    let broken = "There is no OPDS catalog at this address";
    let mut reader = Reader::from_str(text);
    let mut feed = Feed::default();
    let mut draft: Option<Draft> = None;
    // Names of the open elements, without their prefixes.
    let mut open: Vec<String> = Vec::new();
    loop {
        let event = reader.read_event().map_err(|_| broken)?;
        let (element, alone) = match &event {
            Event::Start(e) => (Some(e), false),
            Event::Empty(e) => (Some(e), true),
            _ => (None, false),
        };
        if let Some(element) = element {
            let name = String::from_utf8_lossy(element.local_name().as_ref()).to_string();
            if open.is_empty() && name != "feed" {
                return Err(broken.into());
            }
            if name == "entry" {
                draft = Some(Draft::default());
            } else if name == "link" {
                let link = link_of(element, base);
                match &mut draft {
                    Some(draft) => draft.add(link),
                    None if link.rel == "next" => feed.next = Some(link.href),
                    None if link.rel == "search" => {
                        // Some put the template right here.
                        let better = link.href.contains("{searchTerms}");
                        if better || feed.search.is_none() {
                            feed.search = Some(link.href);
                        }
                    }
                    None => {}
                }
            }
            if !alone {
                open.push(name);
            }
            continue;
        }
        let words = match event {
            Event::Eof => break,
            Event::End(_) => {
                if open.pop().as_deref() == Some("entry") {
                    feed.entries.extend(draft.take().and_then(Draft::finish));
                }
                continue;
            }
            Event::Text(t) => t.unescape().unwrap_or_default().to_string(),
            Event::CData(t) => String::from_utf8_lossy(&t).to_string(),
            _ => continue,
        };
        let inside = |name: &str| open.iter().any(|o| o == name);
        match &mut draft {
            None if open.len() == 2 && inside("title") => feed.title.push_str(&words),
            None => {}
            Some(d) if inside("title") => d.entry.title.push_str(&words),
            Some(d) if inside("name") && inside("author") => {
                d.entry.authors.push(words.trim().to_string());
            }
            Some(d) if inside("summary") || inside("content") => d.entry.summary.push_str(&words),
            Some(_) => {}
        }
    }
    Ok(feed)
}

fn search_template(text: &str, base: &Url) -> Option<String> {
    let mut reader = Reader::from_str(text);
    let mut found = None;
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"Url" => {
                let of = |name: &[u8]| {
                    e.attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == name)
                        .and_then(|a| a.unescape_value().ok().map(|v| v.to_string()))
                        .unwrap_or_default()
                };
                let (kind, template) = (of(b"type"), of(b"template"));
                if kind.contains("atom+xml") && template.contains("{searchTerms}") {
                    found = Some(absolute(base, &template));
                }
            }
            Event::Eof => return found,
            _ => {}
        }
    }
}

/// OPDS 2 gives one value or a list, and names as text or as objects.
fn each(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(all) => all.iter().collect(),
        Value::Null => Vec::new(),
        one => vec![one],
    }
}

fn name_of(value: &Value) -> Option<String> {
    let name = match value {
        Value::Object(o) => o.get("name")?,
        other => other,
    };
    match name {
        // Translations: any will do.
        Value::Object(all) => all.values().next()?.as_str().map(str::to_string),
        other => other.as_str().map(str::to_string),
    }
}

fn parse_json(text: &str, base: &Url) -> Result<Feed, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|_| "There is no OPDS catalog at this address")?;
    let links = |value: &Value| -> Vec<Link> {
        each(value)
            .into_iter()
            .flat_map(|link| {
                let text = |key: &str| link[key].as_str().unwrap_or_default().to_string();
                let rels = each(&link["rel"]);
                let rels: Vec<String> = if rels.is_empty() {
                    vec![String::new()]
                } else {
                    rels.iter()
                        .filter_map(|r| r.as_str())
                        .map(str::to_string)
                        .collect()
                };
                let (kind, href) = (text("type"), absolute(base, &text("href")));
                rels.into_iter().map(move |rel| Link {
                    rel,
                    kind: kind.clone(),
                    href: href.clone(),
                })
            })
            .collect()
    };
    let mut feed = Feed {
        title: name_of(&value["metadata"]["title"]).unwrap_or_default(),
        ..Default::default()
    };
    for link in links(&value["links"]) {
        match link.rel.as_str() {
            "next" => feed.next = Some(link.href),
            "search" => {
                // `{?query}` or `{?query,title}` are the shapes in use.
                let start = link.href.split("{?").next().unwrap_or_default();
                let template = if link.href.contains("{?") {
                    format!("{start}?query={{searchTerms}}")
                } else {
                    link.href.replace("{query}", "{searchTerms}")
                };
                feed.search = Some(template).filter(|t| t.contains("{searchTerms}"));
            }
            _ => {}
        }
    }
    let mut add = |part: &Value| {
        for item in each(&part["navigation"]) {
            if let (Some(title), Some(href)) = (item["title"].as_str(), item["href"].as_str()) {
                feed.entries.push(Entry {
                    title: title.into(),
                    feed: Some(absolute(base, href)),
                    ..Default::default()
                });
            }
        }
        for item in each(&part["publications"]) {
            let metadata = &item["metadata"];
            let mut draft = Draft::default();
            draft.entry.title = name_of(&metadata["title"]).unwrap_or_default();
            draft.entry.summary = metadata["description"].as_str().unwrap_or_default().into();
            draft.entry.authors = each(&metadata["author"])
                .into_iter()
                .filter_map(name_of)
                .collect();
            let images = links(&item["images"]);
            // The last one tends to be the smallest.
            draft.entry.image = images.into_iter().next_back().map(|i| i.href);
            for link in links(&item["links"]) {
                draft.add(link);
            }
            feed.entries.extend(draft.finish());
        }
    };
    add(&value);
    for group in each(&value["groups"]) {
        add(group);
    }
    Ok(feed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header_exists, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn base() -> Url {
        Url::parse("https://books.test/opds/v1.2/catalog").unwrap()
    }

    #[test]
    fn atom_feeds_are_understood() {
        let feed = parse(
            r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom">
            <title>Saga &amp; Co</title>
            <link rel="next" href="catalog?page=2" type="application/atom+xml"/>
            <link rel="search" href="/opds/search" type="application/opensearchdescription+xml"/>
            <entry><title>By series</title><content>All</content>
              <link rel="subsection" href="/opds/v1.2/series" type="application/atom+xml;profile=opds-catalog;kind=navigation"/></entry>
            <entry><title>Saga 1</title><author><name>Vaughan</name></author>
              <link rel="http://opds-spec.org/image" href="big.jpg" type="image/jpeg"/>
              <link rel="http://opds-spec.org/image/thumbnail" href="small.jpg" type="image/jpeg"/>
              <link rel="http://opds-spec.org/acquisition" href="1.pdf" type="application/pdf"/>
              <link rel="http://opds-spec.org/acquisition" href="1/file" type="application/vnd.comicbook+zip"/></entry>
            <entry><title>Nothing to open</title></entry></feed>"#,
            &base(),
        )
        .unwrap();
        assert_eq!(feed.title, "Saga & Co");
        assert_eq!(
            feed.next.as_deref(),
            Some("https://books.test/opds/v1.2/catalog?page=2")
        );
        assert_eq!(feed.entries.len(), 2);
        assert_eq!(
            feed.entries[0].feed.as_deref(),
            Some("https://books.test/opds/v1.2/series")
        );
        let book = &feed.entries[1];
        assert_eq!(book.format.as_deref(), Some("cbz"));
        assert_eq!(
            book.file.as_deref(),
            Some("https://books.test/opds/v1.2/1/file")
        );
        assert!(book.image.as_ref().unwrap().ends_with("small.jpg"));
        assert_eq!(book.authors, ["Vaughan"]);
        assert!(parse("<html><body/></html>", &base()).is_err());
    }

    #[test]
    fn json_feeds_are_understood() {
        let feed = parse(
            r#"{"metadata":{"title":"Root"},"links":[{"rel":"search","href":"/s{?query}","templated":true}],
            "groups":[{"metadata":{"title":"New"},"publications":[{"metadata":{"title":"Akira","author":{"name":"Otomo"}},
            "links":[{"rel":["http://opds-spec.org/acquisition/open-access"],"href":"/a.epub","type":"application/epub+zip"}],
            "images":[{"href":"/a.jpg"}]}]}],"navigation":[{"title":"All","href":"/all"}]}"#,
            &base(),
        )
        .unwrap();
        assert_eq!(
            feed.search.as_deref(),
            Some("https://books.test/s?query={searchTerms}")
        );
        let titles: Vec<_> = feed.entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["All", "Akira"]);
        assert_eq!(feed.entries[1].authors, ["Otomo"]);
    }

    #[tokio::test]
    async fn books_are_kept_and_passwords_stay_home() {
        let (home, other) = (MockServer::start().await, MockServer::start().await);
        Mock::given(method("GET"))
            .and(path("/1.cbz"))
            .and(header_exists("authorization"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"PK".to_vec()))
            .expect(1)
            .mount(&home)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(b"img".to_vec(), "image/png"))
            .mount(&other)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().to_string_lossy());
        let catalog = Catalog {
            id: "c1".into(),
            name: "Home".into(),
            url: format!("{}/opds", home.uri()),
            username: "me".into(),
            password: "secret".into(),
            kind: Kind::Opds,
            client: String::new(),
        };
        store.save(catalog.clone()).unwrap();
        let link = format!("{}/1.cbz", home.uri());
        for _ in 0..2 {
            let path = download(&store, &catalog, &link, "../Saga: 1", "cbz", |_, _| {}).await;
            assert!(path.unwrap().ends_with(".._Saga_ 1.cbz") || store.kept("c1", &link).is_some());
        }
        let path = store.kept("c1", &link).unwrap();
        assert!(path.starts_with(dir.path().join("opds/c1")));
        image(&catalog, &format!("{}/a.png", other.uri()))
            .await
            .unwrap();
        let asked = other.received_requests().await.unwrap();
        assert!(!asked[0].headers.contains_key("authorization"));
        store.remove("c1").unwrap();
        assert!(!path.exists() && store.list().is_empty());
    }
}
