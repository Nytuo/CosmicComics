//! OPDS catalogs: the library as other reading apps understand it, as Atom
//! (1.2, with page streaming) and as JSON (2.0).
//!
//! A feed is built once, then written in either form.

use crate::catalog::record_id;
use crate::commands::lists;
use crate::error::{Error, Result};
use crate::state::AppState;
use cosmic_core::models::{BookRecord, SeriesRecord};
use cosmic_core::services::comic_archive::natural_cmp;
use cosmic_protocol::account::User;
use cosmic_protocol::path::{Target, VirtualPath};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use quick_xml::escape::escape;
use serde_json::{json, Value};
use std::collections::HashMap;

pub const ROOT: &str = "/opds";
const PER_PAGE: usize = 50;
const NAVIGATION: &str = "application/atom+xml;profile=opds-catalog;kind=navigation";
const ACQUISITION: &str = "application/atom+xml;profile=opds-catalog;kind=acquisition";
const OPDS2: &str = "application/opds+json";
const PUBLICATION: &str = "application/opds-publication+json";
const DIVINA: &str = "application/divina+json";
const OPEN_ACCESS: &str = "http://opds-spec.org/acquisition/open-access";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    Atom,
    Json,
}

impl Version {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "v1" | "v1.2" => Some(Self::Atom),
            "v2" | "v2.0" => Some(Self::Json),
            _ => None,
        }
    }

    fn root(self) -> String {
        let name = if self == Self::Atom { "v1" } else { "v2" };
        format!("{ROOT}/{name}")
    }

    pub fn media_type(self) -> &'static str {
        match self {
            Self::Atom => "application/atom+xml;charset=utf-8",
            Self::Json => OPDS2,
        }
    }
}

struct Section {
    path: String,
    title: String,
    summary: String,
    cover: Option<String>,
    /// Whether it leads to books rather than to other sections.
    books: bool,
    updated: String,
}

struct Publication {
    id: String,
    title: String,
    description: String,
    authors: Vec<String>,
    series: Option<String>,
    number: String,
    pages: i64,
    last_page: i64,
    format: &'static str,
    file: String,
    cover: String,
    updated: String,
}

#[derive(Default)]
pub struct Feed {
    path: String,
    title: String,
    sections: Vec<Section>,
    books: Vec<Publication>,
    page: usize,
    total: usize,
    /// Kept in the links to the other pages.
    query: Option<String>,
}

fn encoded(text: &str) -> String {
    utf8_percent_encode(text, NON_ALPHANUMERIC).to_string()
}

fn format_of(file: &str) -> &'static str {
    let ext = file.rsplit('.').next().unwrap_or_default().to_lowercase();
    match ext.as_str() {
        "cbz" | "zip" => "application/vnd.comicbook+zip",
        "cbr" | "rar" => "application/vnd.comicbook-rar",
        "cb7" | "7z" => "application/x-cb7",
        "cbt" | "tar" => "application/x-cbt",
        "pdf" => "application/pdf",
        "epub" => "application/epub+zip",
        _ => "application/octet-stream",
    }
}

fn cover(url: &Option<String>) -> Option<String> {
    let url = url.as_deref().filter(|u| !u.is_empty() && *u != "null")?;
    match VirtualPath::parse(url).map(|p| p.target) {
        Some(Target::Cover { file }) => Some(format!("{ROOT}/media/cover/{}", encoded(&file))),
        _ => url.starts_with("http").then(|| url.to_string()),
    }
}

fn updated(at: &Option<String>, created: &Option<String>) -> String {
    let date = at.as_ref().or(created.as_ref());
    date.and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
        .unwrap_or_default()
        .to_utc()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn publication(book: &BookRecord, series: &HashMap<String, SeriesRecord>) -> Option<Publication> {
    let Some(Target::Book { id, file, .. }) = VirtualPath::parse(&book.path).map(|p| p.target)
    else {
        return None;
    };
    let known = |text: &Option<String>| {
        let text = text.clone().unwrap_or_default();
        if text == "null" {
            String::new()
        } else {
            text
        }
    };
    Some(Publication {
        title: book.title.clone(),
        description: known(&book.description),
        authors: book.creators.iter().map(|c| c.name.clone()).collect(),
        series: book
            .series_id
            .as_ref()
            .and_then(|id| series.get(id))
            .map(|s| s.title.clone()),
        number: known(&book.issue_number),
        pages: book.page_count,
        last_page: book.last_page,
        format: format_of(&file),
        cover: cover(&book.cover_url)
            .unwrap_or_else(|| format!("{ROOT}/media/book/{id}/page/0?w=480")),
        file,
        updated: updated(&book.updated_at, &book.created_at),
        id,
    })
}

/// Books in reading order.
pub fn by_number(a: &BookRecord, b: &BookRecord) -> std::cmp::Ordering {
    let number = |b: &BookRecord| b.issue_number.clone().unwrap_or_default();
    natural_cmp(&number(a), &number(b)).then_with(|| natural_cmp(&a.title, &b.title))
}

/// Builds the feed at `path`, such as `series/abc`.
pub async fn feed(
    state: &AppState,
    user: &User,
    path: &str,
    page: usize,
    query: Option<String>,
) -> Result<Feed> {
    let page = page.max(1);
    let mut feed = Feed {
        path: path.to_string(),
        page,
        ..Default::default()
    };
    let section = |path: &str, title: &str, summary: &str, books: bool| Section {
        path: path.into(),
        title: title.into(),
        summary: summary.into(),
        cover: None,
        books,
        updated: updated(&None, &None),
    };
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        feed.title = state.config.name.clone();
        feed.sections = vec![
            section(
                "reading",
                "Continue reading",
                "Books you have started",
                true,
            ),
            section("new", "Recently added", "The latest books first", true),
            section("series", "Series", "Every series, by name", false),
            section("libraries", "Libraries", "Books by library", false),
            section("lists", "Lists", "Collections and reading lists", false),
        ];
        feed.total = feed.sections.len();
        return Ok(feed);
    }

    let (mut books, series) = state.catalog.records(user).await?;
    books.retain(|b| !b.path.is_empty());
    let known: HashMap<String, SeriesRecord> = series
        .iter()
        .map(|s| (record_id(&s.id), s.clone()))
        .collect();
    let series_sections = |keep: &dyn Fn(&SeriesRecord) -> bool| {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for id in books.iter().filter_map(|b| b.series_id.as_deref()) {
            *counts.entry(id).or_default() += 1;
        }
        let mut found: Vec<&SeriesRecord> = series
            .iter()
            .filter(|s| counts.contains_key(record_id(&s.id).as_str()) && keep(s))
            .collect();
        found.sort_by(|a, b| natural_cmp(&a.title, &b.title));
        found
            .into_iter()
            .map(|s| {
                let id = record_id(&s.id);
                Section {
                    path: format!("series/{}", id.trim_start_matches("series:")),
                    title: s.title.clone(),
                    summary: format!("{} books", counts[id.as_str()]),
                    cover: cover(&s.cover_url),
                    books: true,
                    updated: updated(&s.updated_at, &s.created_at),
                }
            })
            .collect::<Vec<_>>()
    };

    let mut shown: Vec<&BookRecord> = Vec::new();
    match parts.as_slice() {
        ["reading"] => {
            feed.title = "Continue reading".into();
            shown = books.iter().filter(|b| b.reading).collect();
        }
        ["new"] => {
            feed.title = "Recently added".into();
            shown = books.iter().collect();
            shown.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            shown.truncate(PER_PAGE * 4);
        }
        ["series"] => {
            feed.title = "Series".into();
            feed.sections = series_sections(&|_| true);
        }
        ["series", id] => {
            let id = format!("series:{id}");
            feed.title = known
                .get(&id)
                .ok_or(Error::NotFound("Series"))?
                .title
                .clone();
            shown = books
                .iter()
                .filter(|b| b.series_id.as_ref() == Some(&id))
                .collect();
            shown.sort_by(|a, b| by_number(a, b));
        }
        ["libraries"] => {
            feed.title = "Libraries".into();
            for library in state.catalog.scan_paths(user).await? {
                let id = library["id"].as_str().unwrap_or_default();
                let id = id.trim_start_matches("scan_path:");
                let name = library["name"].as_str().unwrap_or_default();
                let path = format!("libraries/{id}");
                feed.sections.push(section(&path, name, "", true));
            }
        }
        ["libraries", id] => {
            let library = state.catalog.scan_paths(user).await?;
            let library = library
                .iter()
                .find(|l| {
                    l["id"]
                        .as_str()
                        .is_some_and(|l| l.ends_with(&format!(":{id}")))
                })
                .ok_or(Error::NotFound("Library"))?;
            feed.title = library["name"].as_str().unwrap_or_default().into();
            shown = books
                .iter()
                .filter(|b| match VirtualPath::parse(&b.path).map(|p| p.target) {
                    Some(Target::Book { library, .. }) => library == *id,
                    _ => false,
                })
                .collect();
            shown.sort_by(|a, b| natural_cmp(&a.title, &b.title));
        }
        ["lists"] => {
            feed.title = "Lists".into();
            for list in lists(state, user)
                .await?
                .iter()
                .filter(|l| l.filter.is_none())
            {
                let path = format!("lists/{}", list.id.trim_start_matches("list:"));
                let mut found = section(&path, &list.name, &list.description, true);
                found.updated = updated(&Some(list.updated_at.clone()), &None);
                feed.sections.push(found);
            }
        }
        ["lists", id] => {
            let id = format!("list:{id}");
            let all = lists(state, user).await?;
            let list = all
                .into_iter()
                .find(|l| l.id == id)
                .ok_or(Error::NotFound("List"))?;
            feed.title = list.name;
            let by_id: HashMap<String, &BookRecord> =
                books.iter().map(|b| (record_id(&b.id), b)).collect();
            let items: Vec<String> = list.entries.into_iter().filter_map(|e| e.item).collect();
            shown = items
                .iter()
                .filter_map(|id| by_id.get(id).copied())
                .collect();
            feed.sections = series_sections(&|s| items.contains(&record_id(&s.id)));
        }
        ["search"] => {
            let wanted = query.unwrap_or_default();
            feed.title = format!("Search: {wanted}");
            let lower = wanted.trim().to_lowercase();
            if !lower.is_empty() {
                let matches = |title: &str| title.to_lowercase().contains(&lower);
                feed.sections = series_sections(&|s| matches(&s.title));
                shown = books.iter().filter(|b| matches(&b.title)).collect();
                shown.sort_by(|a, b| natural_cmp(&a.title, &b.title));
            }
            feed.query = Some(wanted);
        }
        _ => return Err(Error::NotFound("Feed")),
    }

    // Sections come first, then books, over the same pages.
    feed.total = feed.sections.len() + shown.len();
    let start = (page - 1).saturating_mul(PER_PAGE);
    let from_books = start.saturating_sub(feed.sections.len());
    feed.sections = feed
        .sections
        .into_iter()
        .skip(start)
        .take(PER_PAGE)
        .collect();
    let room = PER_PAGE - feed.sections.len();
    feed.books = shown
        .into_iter()
        .skip(from_books)
        .take(room)
        .filter_map(|b| publication(b, &known))
        .collect();
    Ok(feed)
}

/// One book as OPDS 2, with its pages for the clients that can stream them.
pub async fn manifest(state: &AppState, user: &User, id: &str) -> Result<Value> {
    let id = format!("book:{id}");
    let (books, series) = state.catalog.records(user).await?;
    let known = series.into_iter().map(|s| (record_id(&s.id), s)).collect();
    let book = books.iter().find(|b| record_id(&b.id) == id);
    let book = book
        .and_then(|b| publication(b, &known))
        .ok_or(Error::NotFound("Book"))?;
    let mut value = book.json();
    value["@context"] = json!("https://readium.org/webpub-manifest/context.jsonld");
    value["readingOrder"] = (0..book.pages.max(0))
        .map(|n| json!({ "href": format!("{ROOT}/media/book/{}/page/{n}", book.id), "type": "image/jpeg" }))
        .collect();
    Ok(value)
}

impl Feed {
    fn page_link(&self, version: Version, page: usize) -> String {
        let mut link = version.root();
        if !self.path.is_empty() {
            link = format!("{link}/{}", self.path);
        }
        let mut params = Vec::new();
        if let Some(query) = &self.query {
            params.push(format!("q={}", encoded(query)));
        }
        if page > 1 {
            params.push(format!("page={page}"));
        }
        if !params.is_empty() {
            link = format!("{link}?{}", params.join("&"));
        }
        link
    }

    fn links(&self, version: Version) -> Vec<(&'static str, String)> {
        let last = self.total.div_ceil(PER_PAGE).max(1);
        let mut links = vec![
            ("self", self.page_link(version, self.page)),
            ("start", version.root()),
        ];
        if let Some((parent, _)) = self.path.rsplit_once('/') {
            links.push(("up", format!("{}/{parent}", version.root())));
        } else if !self.path.is_empty() {
            links.push(("up", version.root()));
        }
        if self.page > 1 {
            links.push(("previous", self.page_link(version, self.page - 1)));
        }
        if self.page < last {
            links.push(("next", self.page_link(version, self.page + 1)));
        }
        links
    }

    pub fn write(&self, version: Version) -> String {
        match version {
            Version::Atom => self.atom(),
            Version::Json => self.json().to_string(),
        }
    }

    fn atom(&self) -> String {
        let root = Version::Atom.root();
        let newest = self
            .books
            .iter()
            .map(|b| &b.updated)
            .chain(self.sections.iter().map(|s| &s.updated))
            .max()
            .cloned()
            .unwrap_or_else(|| updated(&None, &None));
        let kind = if self.books.is_empty() {
            NAVIGATION
        } else {
            ACQUISITION
        };
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <feed xmlns=\"http://www.w3.org/2005/Atom\" \
             xmlns:dcterms=\"http://purl.org/dc/terms/\" \
             xmlns:opds=\"http://opds-spec.org/2010/catalog\" \
             xmlns:opensearch=\"http://a9.com/-/spec/opensearch/1.1/\" \
             xmlns:pse=\"http://vaemendis.net/opds-pse/ns\">\n\
             <id>urn:cosmic:feed:{}</id>\n<title>{}</title>\n<updated>{newest}</updated>\n\
             <opensearch:totalResults>{}</opensearch:totalResults>\n\
             <opensearch:itemsPerPage>{PER_PAGE}</opensearch:itemsPerPage>\n",
            escape(&self.path),
            escape(&self.title),
            self.total,
        );
        for (rel, href) in self.links(Version::Atom) {
            let kind = if rel == "self" { kind } else { NAVIGATION };
            xml.push_str(&format!(
                "<link rel=\"{rel}\" href=\"{}\" type=\"{kind}\"/>\n",
                escape(&href)
            ));
        }
        xml.push_str(&format!(
            "<link rel=\"search\" href=\"{root}/search.xml\" \
             type=\"application/opensearchdescription+xml\"/>\n"
        ));
        for section in &self.sections {
            let kind = if section.books {
                ACQUISITION
            } else {
                NAVIGATION
            };
            xml.push_str(&format!(
                "<entry>\n<id>urn:cosmic:{path}</id>\n<title>{}</title>\n<updated>{}</updated>\n\
                 <content type=\"text\">{}</content>\n\
                 <link rel=\"subsection\" href=\"{root}/{path}\" type=\"{kind}\"/>\n",
                escape(&section.title),
                section.updated,
                escape(&section.summary),
                path = escape(&section.path),
            ));
            if let Some(cover) = &section.cover {
                xml.push_str(&image_links(cover));
            }
            xml.push_str("</entry>\n");
        }
        for book in &self.books {
            xml.push_str(&book.atom());
        }
        xml.push_str("</feed>\n");
        xml
    }

    fn json(&self) -> Value {
        let root = Version::Json.root();
        let mut links: Vec<Value> = self
            .links(Version::Json)
            .into_iter()
            .map(|(rel, href)| json!({ "rel": rel, "href": href, "type": OPDS2 }))
            .collect();
        links.push(json!({
            "rel": "search",
            "href": format!("{root}/search{{?query}}"),
            "type": OPDS2,
            "templated": true,
        }));
        let mut feed = json!({
            "metadata": {
                "title": self.title,
                "numberOfItems": self.total,
                "itemsPerPage": PER_PAGE,
                "currentPage": self.page,
            },
            "links": links,
        });
        if !self.sections.is_empty() || self.books.is_empty() {
            feed["navigation"] = self
                .sections
                .iter()
                .map(|s| {
                    let mut link = json!({
                        "title": s.title,
                        "href": format!("{root}/{}", s.path),
                        "type": OPDS2,
                        "rel": "subsection",
                    });
                    if let Some(cover) = &s.cover {
                        link["alternate"] = json!([{ "href": cover, "rel": "icon" }]);
                    }
                    link
                })
                .collect();
        }
        if !self.books.is_empty() {
            feed["publications"] = self.books.iter().map(Publication::json).collect();
        }
        feed
    }
}

fn image_links(cover: &str) -> String {
    let cover = escape(cover);
    format!(
        "<link rel=\"http://opds-spec.org/image\" href=\"{cover}\" type=\"image/jpeg\"/>\n\
         <link rel=\"http://opds-spec.org/image/thumbnail\" href=\"{cover}\" type=\"image/jpeg\"/>\n"
    )
}

impl Publication {
    fn download(&self) -> String {
        format!("{ROOT}/media/book/{}/file/{}", self.id, encoded(&self.file))
    }

    /// Folders of images can only be read page by page.
    fn is_file(&self) -> bool {
        self.format != "application/octet-stream"
    }

    fn atom(&self) -> String {
        let mut xml = format!(
            "<entry>\n<id>urn:cosmic:book:{}</id>\n<title>{}</title>\n<updated>{}</updated>\n",
            self.id,
            escape(&self.title),
            self.updated,
        );
        for author in &self.authors {
            xml.push_str(&format!(
                "<author><name>{}</name></author>\n",
                escape(author)
            ));
        }
        if let Some(series) = &self.series {
            xml.push_str(&format!(
                "<category term=\"{0}\" label=\"{0}\"/>\n",
                escape(series)
            ));
        }
        xml.push_str(&format!(
            "<content type=\"text\">{}</content>\n",
            escape(&self.description)
        ));
        xml.push_str(&image_links(&self.cover));
        if self.is_file() {
            xml.push_str(&format!(
                "<link rel=\"{OPEN_ACCESS}\" href=\"{}\" type=\"{}\"/>\n",
                escape(&self.download()),
                self.format
            ));
        }
        if self.pages > 0 {
            let read = if self.last_page > 0 {
                // Counted from 1 here, and from 0 in the address.
                format!(" pse:lastRead=\"{}\"", self.last_page + 1)
            } else {
                String::new()
            };
            xml.push_str(&format!(
                "<link rel=\"http://vaemendis.net/opds-pse/stream\" type=\"image/jpeg\" \
                 href=\"{ROOT}/media/book/{}/page/{{pageNumber}}?w={{maxWidth}}\" \
                 pse:count=\"{}\"{read}/>\n",
                self.id, self.pages
            ));
        }
        xml.push_str("</entry>\n");
        xml
    }

    fn json(&self) -> Value {
        let own = format!("{}/book/{}", Version::Json.root(), self.id);
        let mut metadata = json!({
            "@type": "http://schema.org/ComicIssue",
            "identifier": format!("urn:cosmic:book:{}", self.id),
            "title": self.title,
            "author": self.authors,
            "description": self.description,
            "modified": self.updated,
        });
        let mut links = vec![json!({ "rel": "self", "href": own, "type": PUBLICATION })];
        if self.is_file() {
            links.push(json!({ "rel": OPEN_ACCESS, "href": self.download(), "type": self.format }));
        }
        if self.pages > 0 {
            metadata["numberOfPages"] = json!(self.pages);
            metadata["conformsTo"] = json!("https://readium.org/webpub-manifest/profiles/divina");
            links.push(json!({ "rel": OPEN_ACCESS, "href": own, "type": DIVINA }));
        }
        if let Some(series) = &self.series {
            let mut of = json!({ "name": series });
            if let Ok(position) = self.number.parse::<f64>() {
                of["position"] = json!(position);
            }
            metadata["belongsTo"] = json!({ "series": [of] });
        }
        json!({
            "metadata": metadata,
            "links": links,
            "images": [{ "href": self.cover, "type": "image/jpeg" }],
        })
    }
}

/// Tells clients how to write a search.
pub fn search_description(name: &str, origin: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <OpenSearchDescription xmlns=\"http://a9.com/-/spec/opensearch/1.1/\">\n\
         <ShortName>{}</ShortName>\n<Description>Search the library</Description>\n\
         <InputEncoding>UTF-8</InputEncoding>\n\
         <Url type=\"{ACQUISITION}\" template=\"{}{}/search?q={{searchTerms}}\"/>\n\
         </OpenSearchDescription>\n",
        escape(name),
        escape(origin),
        Version::Atom.root(),
    )
}

/// Tells OPDS 2 clients to ask for a name and a password.
pub fn authentication(name: &str) -> Value {
    json!({
        "id": format!("{}/auth", Version::Json.root()),
        "title": name,
        "description": "Sign in with your account, or with an app key as the password",
        "authentication": [{
            "type": "http://opds-spec.org/auth/basic",
            "labels": { "login": "User name", "password": "Password" },
        }],
    })
}
