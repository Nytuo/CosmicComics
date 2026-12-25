//! How to speak to each tracking service: signing in, finding a series, reading
//! and changing where the reader is in it.

use crate::services::tracker_service::{Change, Failure};
use anyhow::{bail, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use cosmic_protocol::tracker::{TrackerMatch, TrackerService as Service};
use reqwest::{Method, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

const APP: &str = "CosmicComics";
/// MyAnimeList sends readers back to an address that carries the code. Nothing
/// answers there: they copy it from the address bar.
const MAL_BACK: &str = "http://localhost";
/// Shikimori then shows the code on a page of its own.
const SHIKIMORI_BACK: &str = "urn:ietf:wg:oauth:2.0:oob";
/// The client that Kitsu's own documentation gives to every app.
const KITSU_CLIENT: (&str, &str) = (
    "dd031b32d2f56c990b1425efe6c42ad847e7fe3ab46bf1299f05ecd856bdb7dd",
    "54d7307928f63414defd96399fc31ba847961ceaecef3a5fd93144e960c0e151",
);
const JSON_API: &str = "application/vnd.api+json";
/// The lists every MangaUpdates account has.
const MU_READING: i64 = 0;
const MU_COMPLETE: i64 = 2;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Token {
    pub token: String,
    #[serde(default)]
    pub refresh: Option<String>,
    #[serde(default)]
    pub expires_at: Option<i64>,
    /// The client it was given to.
    #[serde(default)]
    pub client: String,
    /// Number of the account, where the service asks for it.
    #[serde(default)]
    pub user: String,
}

/// Where a reader is in a series, according to a service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// Name of the entry in the reader's list, if there is one.
    pub entry: Option<String>,
    pub chapters: i64,
    pub volumes: i64,
    pub last_chapter: Option<i64>,
    pub last_volume: Option<i64>,
    /// No more of it will come out.
    pub ended: bool,
    pub completed: bool,
    /// Being read again: the status stays as it is.
    pub again: bool,
}

/// A title without what sites write differently.
pub fn plain(title: &str) -> String {
    let letters = title.to_lowercase();
    letters.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Services give numbers as numbers or as text.
fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn count(value: &Value) -> i64 {
    let number = value.as_f64().or_else(|| value.as_str()?.parse().ok());
    number.unwrap_or(0.0) as i64
}

fn some_count(value: &Value) -> Option<i64> {
    Some(count(value)).filter(|n| *n > 0)
}

/// The code, alone or in the address of the page one was sent to.
fn code_in(pasted: &str) -> String {
    let query = pasted.split_once('?').map(|(_, query)| query);
    let code = query.and_then(|q| q.split('&').find_map(|p| p.strip_prefix("code=")));
    let code = code.unwrap_or(pasted);
    urlencoding::decode(code).map_or_else(|_| code.into(), |c| c.into_owned())
}

pub struct Sites {
    http: reqwest::Client,
    /// Stands for every service, in tests.
    only: Option<String>,
}

impl Sites {
    pub fn new(only: Option<String>) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent(APP)
            .build()?;
        Ok(Self { http, only })
    }

    fn base<'a>(&'a self, address: &'a str) -> &'a str {
        self.only.as_deref().unwrap_or(address)
    }

    /// How long to wait between two series.
    pub fn pause(&self, service: Service) -> Duration {
        match service {
            // Some thirty requests a minute, and a series takes two.
            Service::Anilist => Duration::from_secs(4),
            // Refuses changes less than five seconds apart.
            Service::Mangaupdates => Duration::from_secs(6),
            _ => Duration::from_secs(2),
        }
    }

    fn site(&self, service: Service) -> &str {
        self.base(match service {
            Service::Anilist => "https://graphql.anilist.co",
            Service::Myanimelist => "https://api.myanimelist.net/v2",
            Service::Kitsu => "https://kitsu.app/api/edge",
            Service::Mangaupdates => "https://api.mangaupdates.com/v1",
            Service::Shikimori => "https://shikimori.io/api",
            Service::Mangabaka => "https://api.mangabaka.org/v1",
        })
    }

    fn token_page(&self, service: Service) -> &str {
        self.base(match service {
            Service::Myanimelist => "https://myanimelist.net/v1/oauth2/token",
            Service::Kitsu => "https://kitsu.app/api/oauth/token",
            _ => "https://shikimori.io/oauth/token",
        })
    }

    /// The page of a series, for people.
    pub fn page(&self, service: Service, media: &str) -> Option<String> {
        if media.is_empty() {
            return None;
        }
        let site = match service {
            Service::Anilist => "https://anilist.co/manga/",
            Service::Myanimelist => "https://myanimelist.net/manga/",
            Service::Kitsu => "https://kitsu.app/manga/",
            Service::Shikimori => "https://shikimori.io/mangas/",
            Service::Mangabaka => "https://mangabaka.org/",
            // Its pages are named by another number.
            Service::Mangaupdates => return None,
        };
        Some(format!("{site}{media}"))
    }

    pub fn sign_in_page(&self, service: Service, client: &str, verifier: &str) -> Result<String> {
        if client.is_empty() {
            bail!("A client ID is needed");
        }
        let client = urlencoding::encode(client);
        Ok(match service {
            Service::Anilist => format!(
                "https://anilist.co/api/v2/oauth/authorize?client_id={client}&response_type=token"
            ),
            // Only knows challenges sent as they are.
            Service::Myanimelist => format!(
                "https://myanimelist.net/v1/oauth2/authorize?response_type=code&client_id={client}\
                 &code_challenge={verifier}&code_challenge_method=plain&redirect_uri={}",
                urlencoding::encode(MAL_BACK)
            ),
            Service::Shikimori => format!(
                "https://shikimori.io/oauth/authorize?response_type=code&client_id={client}\
                 &code_challenge={}&code_challenge_method=S256&scope=user_rates&redirect_uri={}",
                URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
                urlencoding::encode(SHIKIMORI_BACK)
            ),
            _ => bail!("{} has no such page", service.name()),
        })
    }

    async fn tokens(
        &self,
        service: Service,
        client: &str,
        form: &[(&str, &str)],
    ) -> Result<Token, Failure> {
        let request = self.http.post(self.token_page(service)).form(form);
        let answer = self.answer(service, request).await.map_err(|e| match e {
            // How OAuth says that a code or a password is wrong.
            Failure::Refused(_) => Failure::SignedOut,
            other => other,
        })?;
        let token = text(&answer["access_token"]);
        if token.is_empty() {
            return Err(Failure::SignedOut);
        }
        let lasts = answer["expires_in"].as_i64();
        Ok(Token {
            token,
            refresh: answer["refresh_token"].as_str().map(Into::into),
            expires_at: lasts.map(|secs| chrono::Utc::now().timestamp() + secs),
            client: client.into(),
            user: String::new(),
        })
    }

    pub async fn renew(&self, service: Service, old: &Token) -> Result<Token, Failure> {
        let refresh = old.refresh.as_deref().ok_or(Failure::SignedOut)?;
        let mut form = vec![("grant_type", "refresh_token"), ("refresh_token", refresh)];
        if service == Service::Kitsu {
            form.extend([
                ("client_id", KITSU_CLIENT.0),
                ("client_secret", KITSU_CLIENT.1),
            ]);
        } else {
            form.push(("client_id", &old.client));
        }
        let mut token = self.tokens(service, &old.client, &form).await?;
        token.user = old.user.clone();
        if token.refresh.is_none() {
            token.refresh = old.refresh.clone();
        }
        Ok(token)
    }

    /// The name of the account, and what opens it from now on.
    pub async fn sign_in(
        &self,
        service: Service,
        name: &str,
        secret: &str,
        client: &str,
        verifier: &str,
    ) -> Result<(String, Token), Failure> {
        let plain_token = Token {
            token: secret.into(),
            ..Default::default()
        };
        let code = code_in(secret);
        let with_code = |back| {
            [
                ("client_id", client),
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("code_verifier", verifier),
                ("redirect_uri", back),
            ]
        };
        let (name, token) = match service {
            Service::Anilist => {
                let who = self.anilist(Some(secret), "{ Viewer { name } }", json!({}));
                (text(&who.await?["Viewer"]["name"]), plain_token)
            }
            Service::Myanimelist => {
                let form = with_code(MAL_BACK);
                let token = self.tokens(service, client, &form).await?;
                let who = self.get(service, &token, "/users/@me", &[]).await?;
                (text(&who["name"]), token)
            }
            Service::Shikimori => {
                let form = with_code(SHIKIMORI_BACK);
                let mut token = self.tokens(service, client, &form).await?;
                let who = self.get(service, &token, "/users/whoami", &[]).await?;
                token.user = text(&who["id"]);
                (text(&who["nickname"]), token)
            }
            Service::Kitsu => {
                let form = [
                    ("grant_type", "password"),
                    ("username", name),
                    ("password", secret),
                    ("client_id", KITSU_CLIENT.0),
                    ("client_secret", KITSU_CLIENT.1),
                ];
                let mut token = self.tokens(service, "", &form).await?;
                let query = [("filter[self]", "true")];
                let who = self.get(service, &token, "/users", &query).await?;
                token.user = text(&who["data"][0]["id"]);
                (text(&who["data"][0]["attributes"]["name"]), token)
            }
            Service::Mangaupdates => {
                let address = format!("{}/account/login", self.site(service));
                let login = json!({ "username": name, "password": secret });
                let request = self.http.put(address).json(&login);
                let answer = self.answer(service, request).await?;
                let token = Token {
                    token: text(&answer["context"]["session_token"]),
                    ..Default::default()
                };
                if token.token.is_empty() {
                    return Err(Failure::SignedOut);
                }
                (name.to_string(), token)
            }
            Service::Mangabaka => {
                // Any question that needs an account tells whether it works.
                let query = [("series_id", "1")];
                let path = "/my/library/batch";
                self.get(service, &plain_token, path, &query).await?;
                (String::new(), plain_token)
            }
        };
        let name = if name.is_empty() {
            service.name().into()
        } else {
            name
        };
        Ok((name, token))
    }

    pub async fn search(
        &self,
        service: Service,
        token: &Token,
        query: &str,
    ) -> Result<Vec<TrackerMatch>, Failure> {
        let short: String = query.chars().take(64).collect();
        let one = |id: &Value, title: &Value| TrackerMatch {
            id: text(id),
            title: text(title),
        };
        let found: Vec<TrackerMatch> = match service {
            Service::Anilist => {
                let ask = "query ($q: String) { Page(perPage: 10) { media(search: $q, type: MANGA)
                    { id title { userPreferred } } } }";
                let answer = self
                    .anilist(Some(&token.token), ask, json!({ "q": query }))
                    .await?;
                items(&answer["Page"]["media"])
                    .map(|m| one(&m["id"], &m["title"]["userPreferred"]))
                    .collect()
            }
            Service::Myanimelist => {
                let query = [("q", short.as_str()), ("limit", "10"), ("nsfw", "true")];
                let answer = self.get(service, token, "/manga", &query).await?;
                items(&answer["data"])
                    .map(|m| one(&m["node"]["id"], &m["node"]["title"]))
                    .collect()
            }
            Service::Kitsu => {
                let query = [("filter[text]", query), ("page[limit]", "10")];
                let answer = self.get(service, token, "/manga", &query).await?;
                items(&answer["data"])
                    .map(|m| one(&m["id"], &m["attributes"]["canonicalTitle"]))
                    .collect()
            }
            Service::Mangaupdates => {
                let body = json!({ "search": query, "perpage": 10 });
                let path = "/series/search";
                let answer = self.send(service, token, Method::POST, path, &body).await?;
                items(&answer["results"])
                    .map(|m| one(&m["record"]["series_id"], &m["record"]["title"]))
                    .collect()
            }
            Service::Shikimori => {
                let query = [("search", query), ("limit", "10")];
                let answer = self.get(service, token, "/mangas", &query).await?;
                items(&answer).map(|m| one(&m["id"], &m["name"])).collect()
            }
            Service::Mangabaka => {
                let address = self.base("https://api.mangabaka.org/v2").to_string();
                let request = self.http.get(format!("{address}/series/search"));
                let request = request.query(&[("q", query), ("limit", "10")]);
                let request = signed(service, token, request);
                let answer = self.answer(service, request).await?;
                items(&answer["data"])
                    .map(|m| {
                        let merged = &m["merged_with"];
                        let id = if merged.is_number() { merged } else { &m["id"] };
                        one(id, &m["title"])
                    })
                    .collect()
            }
        };
        let known = |m: &TrackerMatch| !m.id.is_empty() && !m.title.is_empty();
        Ok(found.into_iter().filter(known).collect())
    }

    /// The same series on another service. Certain links between services come
    /// first, then titles that are exactly the same.
    pub async fn same_as_anilist(
        &self,
        service: Service,
        token: &Token,
        anilist: i64,
        title: &str,
    ) -> Result<Option<TrackerMatch>, Failure> {
        let found = |id: String| {
            Some(TrackerMatch {
                id,
                title: title.into(),
            })
        };
        if service == Service::Kitsu {
            let id = anilist.to_string();
            let query = [
                ("filter[externalSite]", "anilist/manga"),
                ("filter[externalId]", id.as_str()),
                ("include", "item"),
            ];
            let answer = self.get(service, token, "/mappings", &query).await?;
            let manga = items(&answer["included"]).find(|i| i["type"] == "manga");
            if let Some(manga) = manga {
                return Ok(found(text(&manga["id"])));
            }
        }
        let ask = "query ($id: Int) { Media(id: $id, type: MANGA)
            { idMal title { romaji english native } synonyms } }";
        let answer = self.anilist(None, ask, json!({ "id": anilist })).await?;
        let media = &answer["Media"];
        // Shikimori uses the numbers of MyAnimeList.
        if matches!(service, Service::Myanimelist | Service::Shikimori) {
            return Ok(some_count(&media["idMal"]).and_then(|id| found(id.to_string())));
        }
        let titles: Vec<String> = media["title"]
            .as_object()
            .into_iter()
            .flat_map(|names| names.values())
            .chain(items(&media["synonyms"]))
            .filter_map(Value::as_str)
            .chain([title])
            .map(plain)
            .filter(|t| !t.is_empty())
            .collect();
        let named = media["title"]["romaji"].as_str().unwrap_or(title);
        let results = self.search(service, token, named).await?;
        Ok(results
            .into_iter()
            .find(|r| titles.contains(&plain(&r.title))))
    }

    pub async fn look(
        &self,
        service: Service,
        token: &Token,
        media: &str,
    ) -> Result<Known, Failure> {
        match service {
            Service::Anilist => {
                let ask = "query ($id: Int) { Media(id: $id, type: MANGA) { status chapters volumes
                    mediaListEntry { status progress progressVolumes } } }";
                let vars = json!({ "id": count(&json!(media)) });
                let answer = self.anilist(Some(&token.token), ask, vars).await?;
                let media = &answer["Media"];
                let entry = &media["mediaListEntry"];
                Ok(Known {
                    entry: None,
                    chapters: count(&entry["progress"]),
                    volumes: count(&entry["progressVolumes"]),
                    last_chapter: some_count(&media["chapters"]),
                    last_volume: some_count(&media["volumes"]),
                    ended: media["status"] == "FINISHED",
                    completed: entry["status"] == "COMPLETED",
                    again: entry["status"] == "REPEATING",
                })
            }
            Service::Myanimelist => {
                let query = [("fields", "status,num_chapters,num_volumes,my_list_status")];
                let path = format!("/manga/{media}");
                let answer = self.get(service, token, &path, &query).await?;
                let entry = &answer["my_list_status"];
                Ok(Known {
                    entry: None,
                    chapters: count(&entry["num_chapters_read"]),
                    volumes: count(&entry["num_volumes_read"]),
                    last_chapter: some_count(&answer["num_chapters"]),
                    last_volume: some_count(&answer["num_volumes"]),
                    ended: answer["status"] == "finished",
                    completed: entry["status"] == "completed",
                    again: entry["is_rereading"] == true,
                })
            }
            Service::Kitsu => {
                let query = [
                    ("filter[userId]", token.user.as_str()),
                    ("filter[mangaId]", media),
                    ("include", "manga"),
                ];
                let answer = self.get(service, token, "/library-entries", &query).await?;
                let found = &answer["data"][0];
                let mut manga = answer["included"][0]["attributes"].clone();
                if manga.is_null() {
                    let path = format!("/manga/{media}");
                    let answer = self.get(service, token, &path, &[]).await?;
                    manga = answer["data"]["attributes"].clone();
                }
                let entry = &found["attributes"];
                Ok(Known {
                    entry: Some(text(&found["id"])).filter(|id| !id.is_empty()),
                    chapters: count(&entry["progress"]),
                    // Kitsu counts volumes owned, not volumes read.
                    volumes: 0,
                    last_chapter: some_count(&manga["chapterCount"]),
                    last_volume: some_count(&manga["volumeCount"]),
                    ended: manga["status"] == "finished",
                    completed: entry["status"] == "completed",
                    again: entry["reconsuming"] == true,
                })
            }
            Service::Mangaupdates => {
                let path = format!("/lists/series/{media}");
                let answer = match self.get(service, token, &path, &[]).await {
                    // Not in any list.
                    Err(Failure::Refused(_)) => Value::Null,
                    other => other?,
                };
                let list = answer["list_id"].as_i64();
                Ok(Known {
                    entry: list.map(|id| id.to_string()),
                    chapters: count(&answer["status"]["chapter"]),
                    volumes: count(&answer["status"]["volume"]),
                    completed: list == Some(MU_COMPLETE),
                    ..Default::default()
                })
            }
            Service::Shikimori => {
                let path = format!("/mangas/{media}");
                let manga = self.get(service, token, &path, &[]).await?;
                let query = [
                    ("user_id", token.user.as_str()),
                    ("target_id", media),
                    ("target_type", "Manga"),
                ];
                let rates = self.get(service, token, "/v2/user_rates", &query).await?;
                let entry = &rates[0];
                Ok(Known {
                    entry: Some(text(&entry["id"])).filter(|id| !id.is_empty()),
                    chapters: count(&entry["chapters"]),
                    volumes: count(&entry["volumes"]),
                    last_chapter: some_count(&manga["chapters"]),
                    last_volume: some_count(&manga["volumes"]),
                    ended: manga["status"] == "released",
                    completed: entry["status"] == "completed",
                    again: entry["status"] == "rewatching",
                })
            }
            Service::Mangabaka => {
                let query = [("series_id", media)];
                let path = "/my/library/batch";
                let answer = self.get(service, token, path, &query).await?;
                let entry = &answer["data"][0];
                let none = answer["data"].as_array().is_some_and(Vec::is_empty);
                if !none && entry["state"].is_null() {
                    // Better nothing than writing over progress we cannot read.
                    return Err(Failure::Refused("An answer we do not understand".into()));
                }
                Ok(Known {
                    entry: None,
                    chapters: count(&entry["progress_chapter"]),
                    volumes: count(&entry["progress_volume"]),
                    completed: entry["state"] == "completed",
                    again: entry["state"] == "rereading",
                    ..Default::default()
                })
            }
        }
    }

    pub async fn save(
        &self,
        service: Service,
        token: &Token,
        media: &str,
        known: &Known,
        change: &Change,
    ) -> Result<(), Failure> {
        let number = count(&json!(media));
        // Only what changes is sent.
        let filled = |chapters: &str, volumes: &str, status: Option<&str>| {
            let mut fields = json!({});
            if let Some(n) = change.chapters {
                fields[chapters] = json!(n);
            }
            if let Some(n) = change.volumes {
                fields[volumes] = json!(n);
            }
            if let Some(status) = status {
                fields["status"] = json!(status);
            }
            fields
        };
        let status = |reading, completed| match change.completed {
            true => Some(completed),
            false if known.again => None,
            false => Some(reading),
        };
        match service {
            Service::Anilist => {
                let mut vars = filled("progress", "volumes", status("CURRENT", "COMPLETED"));
                vars["id"] = json!(number);
                let ask = "mutation ($id: Int, $status: MediaListStatus, $progress: Int,
                    $volumes: Int) { SaveMediaListEntry(mediaId: $id, status: $status,
                    progress: $progress, progressVolumes: $volumes) { id } }";
                self.anilist(Some(&token.token), ask, vars).await?;
            }
            Service::Myanimelist => {
                let form = filled(
                    "num_chapters_read",
                    "num_volumes_read",
                    status("reading", "completed"),
                );
                let address = format!("{}/manga/{media}/my_list_status", self.site(service));
                let request = signed(service, token, self.http.put(address)).form(&form);
                self.answer(service, request).await?;
            }
            Service::Kitsu => {
                let mut fields = filled("progress", "volumes", status("current", "completed"));
                if let Some(map) = fields.as_object_mut() {
                    map.remove("volumes");
                }
                let mut data = json!({ "type": "libraryEntries", "attributes": fields });
                let (method, path) = match &known.entry {
                    Some(entry) => {
                        data["id"] = json!(entry);
                        (Method::PATCH, format!("/library-entries/{entry}"))
                    }
                    None => {
                        data["relationships"] = json!({
                            "user": { "data": { "type": "users", "id": token.user } },
                            "media": { "data": { "type": "manga", "id": media } },
                        });
                        (Method::POST, "/library-entries".to_string())
                    }
                };
                let body = json!({ "data": data });
                self.send(service, token, method, &path, &body).await?;
            }
            Service::Mangaupdates => {
                let list = if change.completed {
                    MU_COMPLETE
                } else {
                    MU_READING
                };
                let mut entry = json!({ "series": { "id": number }, "list_id": list });
                if known.entry.is_none() {
                    let path = "/lists/series";
                    let body = json!([entry]);
                    self.send(service, token, Method::POST, path, &body).await?;
                    tokio::time::sleep(self.pause(service)).await;
                }
                entry["status"] = filled("chapter", "volume", None);
                let path = "/lists/series/update";
                let body = json!([entry]);
                self.send(service, token, Method::POST, path, &body).await?;
            }
            Service::Shikimori => {
                let mut rate = filled("chapters", "volumes", status("watching", "completed"));
                let (method, path) = match &known.entry {
                    Some(entry) => (Method::PATCH, format!("/v2/user_rates/{entry}")),
                    None => {
                        rate["user_id"] = json!(token.user);
                        rate["target_id"] = json!(media);
                        rate["target_type"] = json!("Manga");
                        (Method::POST, "/v2/user_rates".to_string())
                    }
                };
                let body = json!({ "user_rate": rate });
                self.send(service, token, method, &path, &body).await?;
            }
            Service::Mangabaka => {
                let mut entry = filled("progress_chapter", "progress_volume", None);
                entry["series_id"] = json!(number);
                if let Some(state) = status("reading", "completed") {
                    entry["state"] = json!(state);
                }
                let path = "/my/library/batch";
                let body = json!([entry]);
                self.send(service, token, Method::POST, path, &body).await?;
            }
        }
        Ok(())
    }

    async fn get(
        &self,
        service: Service,
        token: &Token,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Value, Failure> {
        let request = self.http.get(format!("{}{path}", self.site(service)));
        let request = signed(service, token, request.query(query));
        self.answer(service, request).await
    }

    async fn send(
        &self,
        service: Service,
        token: &Token,
        method: Method,
        path: &str,
        body: &Value,
    ) -> Result<Value, Failure> {
        let request = self
            .http
            .request(method, format!("{}{path}", self.site(service)));
        let mut request = signed(service, token, request).json(body);
        if service == Service::Kitsu {
            request = request.header("content-type", JSON_API);
        }
        self.answer(service, request).await
    }

    async fn anilist(&self, token: Option<&str>, ask: &str, vars: Value) -> Result<Value, Failure> {
        let service = Service::Anilist;
        let mut request = self
            .http
            .post(self.site(service))
            .json(&json!({ "query": ask, "variables": vars }));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let answer = self.answer(service, request).await?;
        if !answer["data"].is_object() {
            return Err(Failure::Later("AniList gave an empty answer".into()));
        }
        Ok(answer["data"].clone())
    }

    async fn answer(&self, service: Service, request: RequestBuilder) -> Result<Value, Failure> {
        let name = service.name();
        let answer = request.send().await.map_err(|e| {
            Failure::Later(format!("{name} cannot be reached: {}", e.without_url()))
        })?;
        let status = answer.status();
        let body: Value = answer.json().await.unwrap_or_default();
        let reason = [
            &body["errors"][0]["message"],
            &body["errors"][0]["detail"],
            &body["reason"],
            &body["message"],
            &body["error"],
        ]
        .into_iter()
        .find_map(Value::as_str)
        .unwrap_or_default();
        match status.as_u16() {
            401 => Err(Failure::SignedOut),
            // AniList says it with a 400, whatever the token.
            _ if reason.eq_ignore_ascii_case("invalid token") => Err(Failure::SignedOut),
            // 412: MangaUpdates wants more time between two changes.
            408 | 412 | 429 | 500.. => Err(Failure::Later(format!("{name} answered {status}"))),
            200..=299 if body["errors"].is_null() => Ok(body),
            _ if !reason.is_empty() => Err(Failure::Refused(format!("{name}: {reason}"))),
            _ => Err(Failure::Refused(format!("{name} answered {status}"))),
        }
    }
}

fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn signed(service: Service, token: &Token, request: RequestBuilder) -> RequestBuilder {
    match service {
        Service::Mangabaka => request.header("x-api-key", &token.token),
        Service::Kitsu => request.bearer_auth(&token.token).header("accept", JSON_API),
        _ => request.bearer_auth(&token.token),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn codes_are_found_in_pasted_addresses() {
        assert_eq!(code_in("abc"), "abc");
        assert_eq!(code_in("http://localhost/?state=1&code=a%2Fb"), "a/b");
    }

    /// Reads and changes progress on a pretended service, then checks what it
    /// was sent.
    async fn tell(service: Service, entry: (&str, Value), verb: &str, to: &str, sent: Value) {
        let web = MockServer::start().await;
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        Mock::given(method("GET"))
            .and(path(entry.0))
            .respond_with(ok(entry.1))
            .mount(&web)
            .await;
        // What else a service may be asked about the series.
        Mock::given(method("GET"))
            .respond_with(ok(json!({ "data": { "attributes": {} } })))
            .with_priority(9)
            .mount(&web)
            .await;
        Mock::given(method(verb))
            .and(path(to))
            .and(body_partial_json(sent))
            .respond_with(ok(json!({})))
            .expect(1)
            .mount(&web)
            .await;
        let sites = Sites::new(Some(web.uri())).unwrap();
        let token = Token {
            user: "7".into(),
            ..Default::default()
        };
        let known = sites.look(service, &token, "5").await.unwrap();
        assert_eq!(known.chapters, 2, "{service:?}");
        let change = Change {
            chapters: Some(3),
            volumes: None,
            completed: false,
        };
        sites
            .save(service, &token, "5", &known, &change)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn each_service_is_told_in_its_own_words() {
        tell(
            Service::Kitsu,
            (
                "/library-entries",
                json!({ "data": [{ "id": "9", "attributes": { "progress": 2 } }] }),
            ),
            "PATCH",
            "/library-entries/9",
            json!({ "data": { "id": "9", "attributes": { "progress": 3, "status": "current" } } }),
        )
        .await;
        tell(
            Service::Mangaupdates,
            (
                "/lists/series/5",
                json!({ "list_id": 1, "status": { "chapter": 2 } }),
            ),
            "POST",
            "/lists/series/update",
            json!([{ "series": { "id": 5 }, "list_id": 0, "status": { "chapter": 3 } }]),
        )
        .await;
        tell(
            Service::Shikimori,
            ("/v2/user_rates", json!([{ "id": 9, "chapters": 2 }])),
            "PATCH",
            "/v2/user_rates/9",
            json!({ "user_rate": { "chapters": 3, "status": "watching" } }),
        )
        .await;
        tell(
            Service::Mangabaka,
            (
                "/my/library/batch",
                json!({ "data": [{ "state": "reading", "progress_chapter": 2 }] }),
            ),
            "POST",
            "/my/library/batch",
            json!([{ "series_id": 5, "state": "reading", "progress_chapter": 3 }]),
        )
        .await;
    }
}
