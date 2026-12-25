//! Sync with Kobo e-readers, which talk to this server as if it were their
//! store. A reader chooses which lists go to the device.

use crate::accounts::KeyOwner;
use crate::catalog::record_id;
use crate::commands::lists;
use crate::error::{Error, Result};
use crate::opds::by_number;
use crate::state::AppState;
use chrono::{DateTime, Utc};
use cosmic_core::models::{BookRecord, SeriesRecord};
use cosmic_core::repositories::surreal_repo::write;
use cosmic_protocol::path::{Target, VirtualPath};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use surrealdb::engine::local::Db;
use surrealdb::Surreal;

/// Changes sent in one answer. The device asks again for the rest.
const PER_SYNC: usize = 100;
const NO_CATEGORY: &str = "00000000-0000-0000-0000-000000000001";

/// What the device was told about a book.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Sent {
    title: String,
    /// Changes with the file or its description.
    content: String,
    /// Changes with the position.
    progress: String,
    /// Removed on the device: not to be sent again.
    #[serde(default)]
    declined: bool,
}

type Shelf = BTreeMap<String, Sent>;

/// The last two states of a device: when an answer gets lost, it asks again
/// from the one before.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Device {
    token: String,
    /// Kept as text: the database has nothing to look up in it.
    sent: String,
    #[serde(default)]
    previous_token: String,
    #[serde(default)]
    previous: String,
}

pub struct Kobo {
    db: Surreal<Db>,
}

impl Kobo {
    pub async fn open(db: Surreal<Db>) -> Result<Self> {
        db.query("DEFINE TABLE IF NOT EXISTS kobo_device SCHEMALESS")
            .await?
            .check()?;
        Ok(Self { db })
    }

    async fn device(&self, key: &str) -> Result<Device> {
        let found: Vec<Device> = self
            .db
            .query("SELECT * OMIT id FROM type::thing('kobo_device', $key)")
            .bind(("key", key.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(found.into_iter().next().unwrap_or_default())
    }

    async fn save(&self, key: &str, device: &Device) -> Result<()> {
        let sql = "UPSERT type::thing('kobo_device', $key) CONTENT $data";
        let vars = [("key", json!(key)), ("data", serde_json::to_value(device)?)];
        Ok(write(&self.db, sql, &vars).await?)
    }

    pub async fn forget(&self, key: &str) -> Result<()> {
        let sql = "DELETE type::thing('kobo_device', $key)";
        Ok(write(&self.db, sql, &[("key", json!(key))]).await?)
    }
}

/// The device only knows UUIDs, and books have none.
fn uuid_of(server: &str, book: &str) -> String {
    let hash = Sha256::digest(format!("{server}/{book}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&hash[..16]);
    bytes[6] = bytes[6] & 0x0f | 0x80;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex = hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn stamp(date: Option<&str>) -> String {
    let date = date.and_then(|d| DateTime::parse_from_rfc3339(d).ok());
    let date = date.map_or_else(DateTime::<Utc>::default, |d| d.to_utc());
    date.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

struct Item {
    uuid: String,
    /// Identifier in addresses.
    id: String,
    record: BookRecord,
    series: Option<String>,
    progressed: String,
}

/// The books of the lists the reader sends to their device.
async fn wanted(state: &AppState, owner: &KeyOwner) -> Result<Vec<Item>> {
    let user = &owner.user;
    let mut chosen: HashSet<String> = HashSet::new();
    for list in lists(state, user).await? {
        if list.kobo && list.mine {
            chosen.extend(list.entries.into_iter().filter_map(|e| e.item));
        }
    }
    if chosen.is_empty() {
        return Ok(Vec::new());
    }
    let (mut books, series) = state.catalog.records(user).await?;
    let states = state.reading.states(&user.id).await?;
    let series: HashMap<String, SeriesRecord> =
        series.into_iter().map(|s| (record_id(&s.id), s)).collect();
    books.sort_by(by_number);
    Ok(books
        .into_iter()
        .filter_map(|record| {
            let book = record_id(&record.id);
            let in_series = record
                .series_id
                .as_ref()
                .is_some_and(|s| chosen.contains(s));
            if !in_series && !chosen.contains(&book) {
                return None;
            }
            let Some(Target::Book { id, .. }) = VirtualPath::parse(&record.path).map(|p| p.target)
            else {
                return None;
            };
            let progressed = states.get(&book).and_then(|s| s.progress_at.clone());
            Some(Item {
                uuid: uuid_of(&state.id, &book),
                id,
                series: record
                    .series_id
                    .as_ref()
                    .and_then(|s| series.get(s))
                    .map(|s| s.title.clone()),
                progressed: stamp(progressed.as_deref()),
                record,
            })
        })
        .collect())
}

/// The book a UUID stands for.
pub async fn find(state: &AppState, owner: &KeyOwner, uuid: &str) -> Result<BookRecord> {
    let items = wanted(state, owner).await?;
    let item = items.into_iter().find(|i| i.uuid == uuid);
    Ok(item.ok_or(Error::NotFound("Book"))?.record)
}

impl Item {
    fn sent(&self) -> Sent {
        let mut hash = Sha256::new();
        hash.update(&self.record.title);
        hash.update(self.record.page_count.to_le_bytes());
        hash.update(self.series.as_deref().unwrap_or_default());
        hash.update(
            self.record
                .extra
                .get("size")
                .map(Value::to_string)
                .unwrap_or_default(),
        );
        Sent {
            title: self.record.title.clone(),
            content: hex::encode(&hash.finalize()[..8]),
            progress: self.progressed.clone(),
            declined: false,
        }
    }

    fn percent(&self) -> i64 {
        let book = &self.record;
        match (book.read, book.page_count) {
            (true, _) => 100,
            (_, count) if count > 1 => (book.last_page * 100 / (count - 1)).clamp(0, 100),
            _ => 0,
        }
    }

    fn metadata(&self, base: &str) -> Value {
        let book = &self.record;
        let authors: Vec<&str> = book.creators.iter().map(|c| c.name.as_str()).collect();
        // Comics are turned into fixed pages. Novels are sent as they are.
        let novel = book.path.to_lowercase().ends_with(".epub");
        let mut value = json!({
            "Categories": [NO_CATEGORY],
            "CoverImageId": self.uuid,
            "CrossRevisionId": self.uuid,
            "CurrentDisplayPrice": { "CurrencyCode": "USD", "TotalAmount": 0 },
            "CurrentLoveDisplayPrice": { "TotalAmount": 0 },
            "Description": book.description,
            "DownloadUrls": [{
                "Format": if novel { "EPUB3" } else { "EPUB3FL" },
                "Size": book.extra.get("size").and_then(Value::as_u64).unwrap_or(1),
                "Url": format!("{base}/download/{}/book.epub", self.id),
                "Platform": "Generic",
            }],
            "EntitlementId": self.uuid,
            "ExternalIds": [],
            "Genre": NO_CATEGORY,
            "IsEligibleForKoboLove": false,
            "IsInternetArchive": false,
            "IsPreOrder": false,
            "IsSocialEnabled": true,
            "Language": "en",
            "PhoneticPronunciations": {},
            "PublicationDate": stamp(book.created_at.as_deref()),
            "Publisher": { "Imprint": "", "Name": null },
            "RevisionId": self.uuid,
            "Title": book.title,
            "WorkId": self.uuid,
            "ContributorRoles": authors.iter().map(|name| json!({ "Name": name })).collect::<Vec<_>>(),
            "Contributors": authors,
        });
        if let Some(series) = &self.series {
            let number = book.issue_number.as_deref().unwrap_or_default();
            let float: f64 = number.parse().unwrap_or(1.0);
            value["Series"] = json!({
                "Name": series,
                "Number": float,
                "NumberFloat": float,
                "Id": uuid_of("series", series),
            });
        }
        value
    }

    fn reading_state(&self) -> Value {
        let book = &self.record;
        let status = match (book.read, book.reading) {
            (true, _) => "Finished",
            (_, true) => "Reading",
            _ => "ReadyToRead",
        };
        let at = &self.progressed;
        json!({
            "EntitlementId": self.uuid,
            "Created": stamp(book.created_at.as_deref()),
            "LastModified": at,
            "PriorityTimestamp": at,
            "StatusInfo": {
                "LastModified": at,
                "Status": status,
                "TimesStartedReading": i64::from(book.read || book.reading),
            },
            "Statistics": { "LastModified": at },
            "CurrentBookmark": {
                "LastModified": at,
                "ProgressPercent": self.percent(),
                "ContentSourceProgressPercent": self.percent(),
            },
        })
    }
}

fn entitlement(uuid: &str, created: &str, removed: bool) -> Value {
    json!({
        "Accessibility": "Full",
        "ActivePeriod": { "From": created },
        "Created": created,
        "CrossRevisionId": uuid,
        "Id": uuid,
        "IsRemoved": removed,
        "IsHiddenFromArchive": false,
        "IsLocked": false,
        "LastModified": stamp(Some(&Utc::now().to_rfc3339())),
        "OriginCategory": "Imported",
        "RevisionId": uuid,
        "Status": "Active",
    })
}

pub struct Changes {
    pub items: Vec<Value>,
    pub token: String,
    pub more: bool,
}

/// What changed since the device last asked.
pub async fn sync(
    state: &AppState,
    owner: &KeyOwner,
    base: &str,
    token: Option<&str>,
) -> Result<Changes> {
    let mut device = state.kobo.device(&owner.key).await?;
    let known = match token {
        Some(t) if !t.is_empty() && t == device.token => &device.sent,
        Some(t) if !t.is_empty() && t == device.previous_token => &device.previous,
        // New, or set up again: it has nothing.
        _ => "",
    };
    let before: Shelf = serde_json::from_str(known).unwrap_or_default();
    let mut after = before.clone();
    let mut items = Vec::new();
    let mut more = false;
    let wanted = wanted(state, owner).await?;
    for item in &wanted {
        let sent = item.sent();
        let created = stamp(item.record.created_at.as_deref());
        let whole = || {
            json!({
                "BookEntitlement": entitlement(&item.uuid, &created, false),
                "BookMetadata": item.metadata(base),
                "ReadingState": item.reading_state(),
            })
        };
        let change = match before.get(&item.uuid) {
            Some(old) if old.declined || *old == sent => continue,
            None => json!({ "NewEntitlement": whole() }),
            Some(old) if old.content != sent.content => json!({ "ChangedEntitlement": whole() }),
            Some(_) => json!({ "ChangedReadingState": { "ReadingState": item.reading_state() } }),
        };
        if items.len() == PER_SYNC {
            more = true;
            break;
        }
        items.push(change);
        after.insert(item.uuid.clone(), sent);
    }
    for (uuid, old) in &before {
        if wanted.iter().any(|i| i.uuid == *uuid) {
            continue;
        }
        if items.len() == PER_SYNC {
            more = true;
            break;
        }
        if !old.declined {
            let mut metadata = json!({ "Title": old.title });
            for id in [
                "CoverImageId",
                "CrossRevisionId",
                "EntitlementId",
                "RevisionId",
                "WorkId",
            ] {
                metadata[id] = json!(uuid);
            }
            items.push(json!({ "ChangedEntitlement": {
                "BookEntitlement": entitlement(uuid, &stamp(None), true),
                "BookMetadata": metadata,
            }}));
        }
        after.remove(uuid);
    }
    let previous = serde_json::to_string(&before)?;
    device = Device {
        previous_token: token.unwrap_or_default().to_string(),
        previous,
        token: crate::random_hex::<8>(),
        sent: serde_json::to_string(&after)?,
    };
    state.kobo.save(&owner.key, &device).await?;
    Ok(Changes {
        items,
        token: device.token,
        more,
    })
}

pub async fn metadata(state: &AppState, owner: &KeyOwner, base: &str, uuid: &str) -> Result<Value> {
    let items = wanted(state, owner).await?;
    let item = items.iter().find(|i| i.uuid == uuid);
    Ok(json!([item.ok_or(Error::NotFound("Book"))?.metadata(base)]))
}

pub async fn reading_state(state: &AppState, owner: &KeyOwner, uuid: &str) -> Result<Value> {
    let items = wanted(state, owner).await?;
    let item = items.iter().find(|i| i.uuid == uuid);
    Ok(json!([item
        .ok_or(Error::NotFound("Book"))?
        .reading_state()]))
}

/// Records what was read on the device.
pub async fn save_state(
    state: &AppState,
    owner: &KeyOwner,
    uuid: &str,
    body: &Value,
) -> Result<Value> {
    let book = find(state, owner, uuid).await?;
    let sent = &body["ReadingStates"][0];
    if !sent.is_object() {
        return Err(Error::invalid("There is no reading state here"));
    }
    let finished = sent["StatusInfo"]["Status"] == "Finished";
    let percent = sent["CurrentBookmark"]["ProgressPercent"].as_f64();
    if finished || percent.is_some() {
        let share = if finished {
            1.0
        } else {
            percent.unwrap_or(0.0) / 100.0
        };
        let id = record_id(&book.id);
        state
            .reading
            .reached(
                &owner.user.id,
                &id,
                share,
                book.page_count,
                finished,
                Utc::now(),
            )
            .await?;
    }
    let now = stamp(Some(&Utc::now().to_rfc3339()));
    let mut result = json!({
        "EntitlementId": uuid,
        "LastModified": now,
        "PriorityTimestamp": now,
    });
    for part in ["CurrentBookmark", "Statistics", "StatusInfo"] {
        if sent[part].is_object() {
            result[format!("{part}Result")] = json!({ "Result": "Success" });
        }
    }
    Ok(json!({ "RequestResult": "Success", "UpdateResults": [result] }))
}

/// Remembers that a book was removed on the device, whose lists stay as they
/// are.
pub async fn decline(state: &AppState, owner: &KeyOwner, uuid: &str) -> Result<()> {
    let mut device = state.kobo.device(&owner.key).await?;
    for text in [&mut device.sent, &mut device.previous] {
        let mut shelf: Shelf = serde_json::from_str(text).unwrap_or_default();
        shelf.entry(uuid.to_string()).or_default().declined = true;
        *text = serde_json::to_string(&shelf)?;
    }
    state.kobo.save(&owner.key, &device).await
}

/// The addresses the device needs. Those left out are parts of the store.
pub fn resources(base: &str) -> Value {
    json!({ "Resources": {
        "image_host": base,
        "image_url_template": format!("{base}/{{ImageId}}/{{width}}/{{height}}/false/image.jpg"),
        "image_url_quality_template":
            format!("{base}/{{ImageId}}/{{width}}/{{height}}/{{Quality}}/isGreyscale/image.jpg"),
        "library_sync": format!("{base}/v1/library/sync"),
        "library_items": format!("{base}/v1/library"),
        "library_metadata": format!("{base}/v1/library/{{Ids}}/metadata"),
        "reading_state": format!("{base}/v1/library/{{Ids}}/state"),
        "delete_entitlement": format!("{base}/v1/library/{{Ids}}"),
        "device_auth": format!("{base}/v1/auth/device"),
        "device_refresh": format!("{base}/v1/auth/refresh"),
        "tags": format!("{base}/v1/library/tags"),
        "user_profile": format!("{base}/v1/user/profile"),
        "user_loyalty_benefits": format!("{base}/v1/user/loyalty/benefits"),
        "get_tests_request": format!("{base}/v1/analytics/gettests"),
        "post_analytics_event": format!("{base}/v1/analytics/event"),
        "assets": format!("{base}/v1/assets"),
        "deals": format!("{base}/v1/deals"),
        "affiliaterequest": format!("{base}/v1/affiliate"),
        "kobo_audiobooks_enabled": "False",
        "kobo_nativeborrow_enabled": "False",
        "kobo_onestorelibrary_enabled": "False",
        "kobo_subscriptions_enabled": "False",
        "use_one_store": "False",
    }})
}
