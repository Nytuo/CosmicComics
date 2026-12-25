//! Telling AniList, MyAnimeList and others what readers have read.
//!
//! What a reader finishes waits in the database until each service has heard of
//! it, so nothing is lost while one cannot be reached. Progress there only ever
//! goes up. How each service is spoken to is in [`crate::services::tracker_sites`].

use crate::models::SeriesRecord;
use crate::providers::ProviderKind;
use crate::repositories::surreal_repo::write;
use crate::services::tracker_sites::{plain, Known, Sites, Token};
use anyhow::{anyhow, bail, Result};
use cosmic_protocol::tracker::{TrackerAccount, TrackerLink, TrackerMatch, TrackerService};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::future::Future;
use surrealdb::engine::local::Db;
use surrealdb::Surreal;
use tokio::sync::Notify;

/// Books at least this long are volumes when nothing else tells.
const VOLUME_PAGES: i64 = 90;
/// Tokens about to end are renewed before they are used.
const MARGIN_SECS: i64 = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Account {
    reader: String,
    #[serde(default)]
    service: TrackerService,
    name: String,
    #[serde(flatten)]
    token: Token,
    #[serde(default)]
    error: Option<String>,
}

/// A finished book, or a series of which every book has to be looked at.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Waiting {
    pub reader: String,
    pub item: String,
    #[serde(default)]
    pub service: TrackerService,
}

/// The series of a service that a series of the library is.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Link {
    reader: String,
    series: String,
    service: TrackerService,
    /// Empty when the reader does not want it tracked there.
    media: String,
    title: String,
}

/// What a sign-in page has to be answered with.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pending {
    client: String,
    verifier: String,
}

/// What matters of a book.
#[derive(Debug, Clone, Default)]
pub struct TrackedBook {
    /// Name of its file, which often says "vol" or "ch".
    pub name: String,
    pub number: String,
    pub pages: i64,
    pub read: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// Asking again will give the same answer.
    Refused(String),
    /// The reader has to connect their account again.
    SignedOut,
    /// Out of reach, or too busy.
    Later(String),
}

impl Failure {
    fn told(self, service: TrackerService) -> anyhow::Error {
        match self {
            Self::SignedOut => anyhow!("{} does not accept this sign-in", service.name()),
            Self::Refused(m) | Self::Later(m) => anyhow!(m),
        }
    }
}

pub struct Trackers {
    db: Surreal<Db>,
    sites: Sites,
    /// Rung when something is waiting.
    pub bell: Notify,
}

impl Trackers {
    pub async fn open(db: Surreal<Db>) -> Result<Self> {
        Self::with(db, Sites::new(None)?).await
    }

    /// Every service at one address, for tests.
    pub async fn at(db: Surreal<Db>, url: &str) -> Result<Self> {
        Self::with(db, Sites::new(Some(url.into()))?).await
    }

    async fn with(db: Surreal<Db>, sites: Sites) -> Result<Self> {
        db.query(
            "DEFINE TABLE IF NOT EXISTS reader_tracker SCHEMALESS;
             DEFINE TABLE IF NOT EXISTS reader_tracker_pending SCHEMALESS;
             DEFINE TABLE IF NOT EXISTS reader_tracker_link SCHEMALESS;
             DEFINE TABLE IF NOT EXISTS reader_finished SCHEMALESS;",
        )
        .await?
        .check()?;
        Ok(Self {
            db,
            sites,
            bell: Notify::new(),
        })
    }

    async fn rows<T: DeserializeOwned>(&self, sql: &str, vars: Value) -> Result<Vec<T>> {
        let mut query = self.db.query(sql.to_string());
        for (name, value) in vars.as_object().into_iter().flatten() {
            query = query.bind((name.clone(), value.clone()));
        }
        Ok(query.await?.check()?.take(0)?)
    }

    async fn accounts(&self, reader: &str) -> Result<Vec<Account>> {
        let sql = "SELECT * OMIT id FROM reader_tracker WHERE reader = $reader";
        self.rows(sql, json!({ "reader": reader })).await
    }

    async fn account(&self, reader: &str, service: TrackerService) -> Result<Account> {
        let all = self.accounts(reader).await?;
        let found = all.into_iter().find(|a| a.service == service);
        found.ok_or_else(|| anyhow!("{} is not connected", service.name()))
    }

    async fn keep(&self, account: &Account) -> Result<()> {
        let account = serde_json::to_value(account)?;
        let sql = "UPSERT type::thing('reader_tracker', [$a.reader, $a.service]) CONTENT $a";
        Ok(write(&self.db, sql, &[("a", account)]).await?)
    }

    pub async fn status(&self, reader: &str) -> Result<Vec<TrackerAccount>> {
        let shown = |a: Account| TrackerAccount {
            service: a.service,
            name: a.name,
            error: a.error,
        };
        Ok(self
            .accounts(reader)
            .await?
            .into_iter()
            .map(shown)
            .collect())
    }

    /// The page where a service asks the reader to let us in.
    pub async fn begin(
        &self,
        reader: &str,
        service: TrackerService,
        client: &str,
    ) -> Result<String> {
        let pending = Pending {
            client: client.trim().into(),
            verifier: (0..8)
                .map(|_| format!("{:08x}", rand::random::<u32>()))
                .collect(),
        };
        let page = self
            .sites
            .sign_in_page(service, &pending.client, &pending.verifier)?;
        let vars = json!({ "reader": reader, "service": service, "p": pending });
        self.write(
            "UPSERT type::thing('reader_tracker_pending', [$reader, $service]) CONTENT $p",
            vars,
        )
        .await?;
        Ok(page)
    }

    async fn write(&self, sql: &str, vars: Value) -> Result<()> {
        let vars: Vec<(&str, Value)> = vars
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| (name.as_str(), value.clone()))
            .collect();
        Ok(write(&self.db, sql, &vars).await?)
    }

    /// Connects a reader with what the service gave them: a token, a code, or
    /// the name and password they have there. Passwords are not kept.
    pub async fn connect(
        &self,
        reader: &str,
        service: TrackerService,
        name: &str,
        secret: &str,
    ) -> Result<TrackerAccount> {
        let pending: Vec<Pending> = self
            .rows(
                "SELECT * OMIT id FROM type::thing('reader_tracker_pending', [$reader, $service])",
                json!({ "reader": reader, "service": service }),
            )
            .await?;
        let (client, verifier) = pending
            .into_iter()
            .next()
            .map(|p| (p.client, p.verifier))
            .unwrap_or_default();
        let answer = self
            .sites
            .sign_in(service, name.trim(), secret.trim(), &client, &verifier)
            .await;
        let (name, token) = answer.map_err(|e| e.told(service))?;
        let account = Account {
            reader: reader.into(),
            service,
            name,
            token,
            error: None,
        };
        self.keep(&account).await?;
        self.bell.notify_one();
        Ok(TrackerAccount {
            service,
            name: account.name,
            error: None,
        })
    }

    pub async fn disconnect(&self, reader: &str, service: TrackerService) -> Result<()> {
        self.write(
            "DELETE type::thing('reader_tracker', [$reader, $service]);
             DELETE type::thing('reader_tracker_pending', [$reader, $service]);
             DELETE reader_finished WHERE reader = $reader AND service = $service;",
            json!({ "reader": reader, "service": service }),
        )
        .await
    }

    pub async fn delete_reader(&self, reader: &str) -> Result<()> {
        for service in TrackerService::ALL {
            self.disconnect(reader, *service).await?;
        }
        self.write(
            "DELETE reader_tracker_link WHERE reader = $reader",
            json!({ "reader": reader }),
        )
        .await
    }

    /// Takes note that a reader finished a book, or books of a series.
    pub async fn finished(&self, reader: &str, item: &str) -> Result<()> {
        let accounts = self.accounts(reader).await?;
        for account in &accounts {
            let waiting = Waiting {
                reader: reader.into(),
                item: item.into(),
                service: account.service,
            };
            let sql =
                "UPSERT type::thing('reader_finished', [$w.reader, $w.item, $w.service]) CONTENT $w";
            self.write(sql, json!({ "w": waiting })).await?;
        }
        if !accounts.is_empty() {
            self.bell.notify_one();
        }
        Ok(())
    }

    pub async fn waiting(&self) -> Result<Vec<Waiting>> {
        let sql = "SELECT * OMIT id FROM reader_finished ORDER BY service";
        self.rows(sql, json!({})).await
    }

    /// Tells the services about everything that waits. `load` gives the series
    /// an item is part of, with its books as their reader left them.
    pub async fn send_all<F, L>(&self, load: F) -> Result<()>
    where
        F: Fn(Waiting) -> L,
        L: Future<Output = Option<(SeriesRecord, Vec<TrackedBook>)>>,
    {
        let mut sent = HashSet::new();
        // One that is out of reach does not keep the others waiting.
        let mut away: HashSet<TrackerService> = HashSet::new();
        for waiting in self.waiting().await? {
            let service = waiting.service;
            if away.contains(&service) {
                continue;
            }
            let Ok(mut account) = self.account(&waiting.reader, service).await else {
                self.forget(&waiting).await?;
                continue;
            };
            // Not again before the reader has connected again.
            if account.error.is_some() {
                continue;
            }
            let Some((series, books)) = load(waiting.clone()).await else {
                self.forget(&waiting).await?;
                continue;
            };
            let seen = (waiting.reader.clone(), service, id_of(&series));
            if sent.contains(&seen) {
                self.forget(&waiting).await?;
                continue;
            }
            if sent.iter().any(|(_, done, _)| *done == service) {
                tokio::time::sleep(self.sites.pause(service)).await;
            }
            match self.send(&mut account, &series, &books).await {
                Ok(()) => {
                    sent.insert(seen);
                    self.forget(&waiting).await?;
                }
                Err(Failure::Refused(reason)) => {
                    tracing::warn!("{} refused '{}': {reason}", service.name(), series.title);
                    self.forget(&waiting).await?;
                }
                Err(Failure::SignedOut) => {
                    let name = service.name();
                    account.error = Some(format!("{name} no longer accepts this connection"));
                    self.keep(&account).await?;
                }
                Err(Failure::Later(reason)) => {
                    tracing::debug!("{} has to wait: {reason}", service.name());
                    away.insert(service);
                }
            }
        }
        Ok(())
    }

    async fn forget(&self, waiting: &Waiting) -> Result<()> {
        let sql = "DELETE reader_finished
                   WHERE reader = $w.reader AND item = $w.item AND service = $w.service";
        self.write(sql, json!({ "w": waiting })).await
    }

    /// Renews a token that is about to end.
    async fn refresh(&self, account: &mut Account) -> Result<(), Failure> {
        let now = chrono::Utc::now().timestamp();
        let ends = account.token.expires_at;
        if ends.is_none_or(|end| end - MARGIN_SECS > now) {
            return Ok(());
        }
        account.token = self.sites.renew(account.service, &account.token).await?;
        // The old one may not work any more: losing the new one signs out.
        let kept = self.keep(account).await;
        kept.map_err(|e| Failure::Later(e.to_string()))
    }

    async fn send(
        &self,
        account: &mut Account,
        series: &SeriesRecord,
        books: &[TrackedBook],
    ) -> Result<(), Failure> {
        let reached = progress(series, books);
        if reached == Reached::default() {
            return Ok(());
        }
        self.refresh(account).await?;
        let Some(media) = self.media(account, series).await? else {
            return Ok(());
        };
        let service = account.service;
        let known = self.sites.look(service, &account.token, &media).await?;
        match change(&known, reached) {
            Some(change) => {
                self.sites
                    .save(service, &account.token, &media, &known, &change)
                    .await
            }
            None => Ok(()),
        }
    }

    async fn links(&self, reader: &str, series: &str) -> Result<Vec<Link>> {
        let sql = "SELECT * OMIT id FROM reader_tracker_link
                   WHERE reader = $reader AND series = $series";
        self.rows(sql, json!({ "reader": reader, "series": series }))
            .await
    }

    /// What a series is called on a service. Only looked for when AniList knows
    /// the series: a comic can have the name of an unrelated manga.
    async fn media(
        &self,
        account: &Account,
        series: &SeriesRecord,
    ) -> Result<Option<String>, Failure> {
        let later = |e: anyhow::Error| Failure::Later(e.to_string());
        let id = id_of(series);
        let service = account.service;
        let links = self.links(&account.reader, &id).await.map_err(later)?;
        if let Some(link) = links.into_iter().find(|l| l.service == service) {
            return Ok(Some(link.media).filter(|m| !m.is_empty()));
        }
        let Some(anilist) = anilist_id(series) else {
            return Ok(None);
        };
        if service == TrackerService::Anilist {
            return Ok(Some(anilist.to_string()));
        }
        let found = self
            .sites
            .same_as_anilist(service, &account.token, anilist, &series.title)
            .await?;
        if let Some(found) = &found {
            self.link(&account.reader, &id, service, Some(found))
                .await
                .map_err(later)?;
        }
        Ok(found.map(|f| f.id))
    }

    /// Where a series is tracked, for each service the reader connected.
    pub async fn linked(&self, reader: &str, series: &SeriesRecord) -> Result<Vec<TrackerLink>> {
        let links = self.links(reader, &id_of(series)).await?;
        let anilist = anilist_id(series);
        Ok(self
            .accounts(reader)
            .await?
            .into_iter()
            .map(|account| {
                let service = account.service;
                let link = links.iter().find(|l| l.service == service);
                let own = anilist
                    .filter(|_| service == TrackerService::Anilist && link.is_none())
                    .map(|id| (id.to_string(), series.title.clone()));
                let (media, title) = link
                    .map(|l| (l.media.clone(), l.title.clone()))
                    .or(own)
                    .unwrap_or_default();
                TrackerLink {
                    service,
                    page: self.sites.page(service, &media),
                    automatic: link.is_none() && anilist.is_some(),
                    title,
                    media,
                }
            })
            .collect())
    }

    /// Chooses what a series is on a service, or that it is not tracked there.
    pub async fn link(
        &self,
        reader: &str,
        series: &str,
        service: TrackerService,
        found: Option<&TrackerMatch>,
    ) -> Result<()> {
        if found.is_some_and(|f| f.id.is_empty() || f.id.len() > 40 || f.title.len() > 1000) {
            bail!("This is not a series of {}", service.name());
        }
        let link = Link {
            reader: reader.into(),
            series: series.into(),
            service,
            media: found.map(|f| f.id.clone()).unwrap_or_default(),
            title: found.map(|f| f.title.clone()).unwrap_or_default(),
        };
        self.write(
            "UPSERT type::thing('reader_tracker_link', [$l.reader, $l.series, $l.service]) CONTENT $l",
            json!({ "l": link }),
        )
        .await
    }

    pub async fn search(
        &self,
        reader: &str,
        service: TrackerService,
        query: &str,
    ) -> Result<Vec<TrackerMatch>> {
        let mut account = self.account(reader, service).await?;
        let query = query.trim();
        if plain(query).is_empty() {
            return Ok(Vec::new());
        }
        self.refresh(&mut account)
            .await
            .map_err(|e| e.told(service))?;
        let found = self.sites.search(service, &account.token, query).await;
        found.map_err(|e| e.told(service))
    }
}

fn id_of(series: &SeriesRecord) -> String {
    series
        .id
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default()
}

fn anilist_id(series: &SeriesRecord) -> Option<i64> {
    let anilist = series.provider_id == ProviderKind::Anilist.id();
    series.external_id.parse().ok().filter(|_| anilist)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Reached {
    pub chapters: i64,
    pub volumes: i64,
}

enum Unit {
    Chapter,
    Volume,
}

/// "Vol. 3", "v03", "Tome 3", "ch 12", "c012": what the name says the book is.
fn named_unit(name: &str) -> Option<(Unit, Option<i64>)> {
    let name = name.to_lowercase();
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    words.iter().enumerate().find_map(|(index, word)| {
        let digits = word.find(|c: char| c.is_ascii_digit());
        let (letters, number) = word.split_at(digits.unwrap_or(word.len()));
        let number = match digits {
            Some(_) => number.parse().ok(),
            None => words.get(index + 1).and_then(|next| next.parse().ok()),
        };
        let unit = match letters {
            "vol" | "volume" | "tome" | "band" | "tomo" => Unit::Volume,
            "ch" | "chap" | "chapter" | "chapitre" | "kapitel" | "capitulo" | "capitolo" => {
                Unit::Chapter
            }
            // One letter means something only right before a number.
            "v" | "t" if digits.is_some() => Unit::Volume,
            "c" if digits.is_some() => Unit::Chapter,
            _ => return None,
        };
        number.is_some().then_some((unit, number))
    })
}

/// How far the read books go in their series.
fn progress(series: &SeriesRecord, books: &[TrackedBook]) -> Reached {
    let mut reached = Reached::default();
    for book in books.iter().filter(|b| b.read) {
        let own = book.number.trim().trim_start_matches('#').parse::<f64>();
        let own = own.ok().map(|n| n.floor() as i64);
        let (unit, number) = named_unit(&book.name).unwrap_or_else(|| {
            let fits = own.is_some_and(|n| series.volumes.is_some_and(|v| n <= v));
            let volume = match book.pages {
                0 => fits,
                pages => pages >= VOLUME_PAGES,
            };
            (if volume { Unit::Volume } else { Unit::Chapter }, own)
        });
        let number = number.filter(|n| (1..100_000).contains(n)).unwrap_or(0);
        match unit {
            Unit::Volume => reached.volumes = reached.volumes.max(number),
            Unit::Chapter => reached.chapters = reached.chapters.max(number),
        }
    }
    reached
}

/// What to change on a service, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub chapters: Option<i64>,
    pub volumes: Option<i64>,
    /// Whether the series was read to its end.
    pub completed: bool,
}

fn change(known: &Known, reached: Reached) -> Option<Change> {
    if known.completed {
        return None;
    }
    // Extras and omnibus editions can go past the end.
    let capped = |n: i64, last: Option<i64>| last.map_or(n, |last| n.min(last));
    let chapters = capped(reached.chapters, known.last_chapter);
    let volumes = capped(reached.volumes, known.last_volume);
    let change = Change {
        chapters: Some(chapters).filter(|n| *n > known.chapters),
        volumes: Some(volumes).filter(|n| *n > known.volumes),
        completed: known.ended
            && (known.last_chapter.is_some_and(|last| chapters >= last)
                || known.last_volume.is_some_and(|last| volumes >= last)),
    };
    (change.chapters.is_some() || change.volumes.is_some()).then_some(change)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::surreal_repo::SurrealRepo;
    use wiremock::matchers::{body_string_contains, header};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn book(name: &str, number: &str, pages: i64) -> TrackedBook {
        TrackedBook {
            name: name.into(),
            number: number.into(),
            pages,
            read: true,
        }
    }

    fn series() -> SeriesRecord {
        let anilist = ProviderKind::Anilist.id();
        let record = json!({
            "title": "Berserk", "external_id": "30002", "provider_id": anilist, "provider_name": "",
            "path": "", "score": 0, "genres": [], "characters": [], "staff": [],
            "favorite": false, "lock": false,
        });
        serde_json::from_value(record).unwrap()
    }

    #[test]
    fn chapters_and_volumes_are_told_apart() {
        let reach = |books: &[TrackedBook]| {
            let r = progress(&series(), books);
            (r.chapters, r.volumes)
        };
        assert_eq!(reach(&[book("Berserk v03.cbz", "", 200)]), (0, 3));
        assert_eq!(
            reach(&[book("Berserk - Tome 12 (2004).cbz", "4", 20)]),
            (0, 12)
        );
        assert_eq!(reach(&[book("Berserk ch. 101.cbz", "101", 150)]), (101, 0));
        assert_eq!(reach(&[book("Berserk c007.cbz", "", 0)]), (7, 0));
        // Nothing says: long books are volumes.
        assert_eq!(reach(&[book("Berserk 5.cbz", "5", 220)]), (0, 5));
        assert_eq!(reach(&[book("Berserk 5.5.cbz", "5.5", 18)]), (5, 0));
        let mut unread = book("Berserk v09.cbz", "9", 200);
        unread.read = false;
        assert_eq!(reach(&[unread, book("Volume of tales.cbz", "", 9)]), (0, 0));
    }

    #[test]
    fn progress_never_goes_back() {
        let at = |chapters, volumes| Reached { chapters, volumes };
        let first = change(&Known::default(), at(3, 0)).unwrap();
        assert_eq!((first.chapters, first.volumes), (Some(3), None));
        let known = Known {
            chapters: 5,
            volumes: 1,
            last_chapter: Some(10),
            last_volume: Some(2),
            ended: true,
            ..Default::default()
        };
        assert!(change(&known, at(5, 1)).is_none());
        let last = change(&known, at(0, 7)).unwrap();
        assert_eq!((last.volumes, last.completed), (Some(2), true));
    }

    #[tokio::test]
    async fn what_was_read_waits_until_anilist_answers() {
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(&dir.path().to_string_lossy())
            .await
            .unwrap();
        let web = MockServer::start().await;
        let trackers = Trackers::at(repo.db().clone(), &web.uri()).await.unwrap();
        trackers.finished("ann", "book:1").await.unwrap();
        assert!(
            trackers.waiting().await.unwrap().is_empty(),
            "not connected"
        );

        let answer =
            |data: Value| ResponseTemplate::new(200).set_body_json(json!({ "data": data }));
        Mock::given(body_string_contains("Viewer"))
            .and(header("authorization", "Bearer tok"))
            .respond_with(answer(json!({ "Viewer": { "name": "Ann" } })))
            .mount(&web)
            .await;
        assert_eq!(
            trackers
                .connect("ann", TrackerService::Anilist, "", " tok ")
                .await
                .unwrap()
                .name,
            "Ann"
        );
        trackers.finished("ann", "book:1").await.unwrap();
        trackers.finished("ann", "book:2").await.unwrap();

        let load = |_: Waiting| async { Some((series(), vec![book("Berserk v03.cbz", "3", 200)])) };
        let busy = Mock::given(body_string_contains("mediaListEntry"))
            .respond_with(ResponseTemplate::new(429))
            .mount_as_scoped(&web)
            .await;
        trackers.send_all(load).await.unwrap();
        assert_eq!(trackers.waiting().await.unwrap().len(), 2);
        drop(busy);

        Mock::given(body_string_contains("mediaListEntry"))
            .respond_with(answer(
                json!({ "Media": { "status": "RELEASING", "mediaListEntry": null } }),
            ))
            .expect(1)
            .mount(&web)
            .await;
        Mock::given(body_string_contains("SaveMediaListEntry"))
            .and(body_string_contains("\"volumes\":3"))
            .respond_with(answer(json!({ "SaveMediaListEntry": { "id": 1 } })))
            .expect(1)
            .mount(&web)
            .await;
        trackers.send_all(load).await.unwrap();
        assert!(trackers.waiting().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn myanimelist_learns_of_what_anilist_knows() {
        use wiremock::matchers::{method, path};
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(&dir.path().to_string_lossy())
            .await
            .unwrap();
        let web = MockServer::start().await;
        let trackers = Trackers::at(repo.db().clone(), &web.uri()).await.unwrap();
        let service = TrackerService::Myanimelist;
        let page = trackers.begin("ann", service, "client").await.unwrap();
        assert!(page.contains("code_challenge="), "{page}");

        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        let tokens = |access: &str, secs: i64| {
            ok(json!({ "access_token": access, "refresh_token": "again", "expires_in": secs }))
        };
        // Ends at once, so that it has to be renewed before the first use.
        Mock::given(body_string_contains("grant_type=authorization_code"))
            .and(body_string_contains("code=abc&"))
            .respond_with(tokens("one", 1))
            .expect(1)
            .mount(&web)
            .await;
        Mock::given(body_string_contains("grant_type=refresh_token"))
            .respond_with(tokens("two", 3600))
            .expect(1)
            .mount(&web)
            .await;
        Mock::given(path("/users/@me"))
            .respond_with(ok(json!({ "name": "Ann" })))
            .mount(&web)
            .await;
        let pasted = "http://localhost/?code=abc&state=x";
        let account = trackers.connect("ann", service, "", pasted).await.unwrap();
        assert_eq!(account.name, "Ann");

        Mock::given(body_string_contains("idMal"))
            .respond_with(ok(
                json!({ "data": { "Media": { "idMal": 2, "title": {} } } }),
            ))
            .mount(&web)
            .await;
        Mock::given(method("GET"))
            .and(path("/manga/2"))
            .and(header("authorization", "Bearer two"))
            .respond_with(ok(json!({ "id": 2, "num_chapters": 0, "num_volumes": 0,
                "status": "currently_publishing", "my_list_status": { "num_volumes_read": 1 } })))
            .mount(&web)
            .await;
        Mock::given(method("PUT"))
            .and(path("/manga/2/my_list_status"))
            .and(body_string_contains("num_volumes_read=3"))
            .and(body_string_contains("status=reading"))
            .respond_with(ok(json!({})))
            .expect(1)
            .mount(&web)
            .await;
        trackers.finished("ann", "book:1").await.unwrap();
        let load = |_: Waiting| async { Some((series(), vec![book("Berserk v03.cbz", "3", 200)])) };
        trackers.send_all(load).await.unwrap();
        assert!(trackers.waiting().await.unwrap().is_empty());
        assert_eq!(
            trackers.linked("ann", &series()).await.unwrap()[0].media,
            "2"
        );

        // Told not to track it, nothing more is sent.
        trackers.link("ann", "", service, None).await.unwrap();
        trackers.finished("ann", "book:2").await.unwrap();
        trackers.send_all(load).await.unwrap();
        assert!(trackers.waiting().await.unwrap().is_empty());
    }
}
