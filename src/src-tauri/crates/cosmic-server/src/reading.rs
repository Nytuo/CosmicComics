//! What belongs to one reader: progress, favorites, ratings, bookmarks,
//! sessions and preferences. Books themselves are shared.

use crate::error::Result;
use chrono::{DateTime, Utc};
use cosmic_core::models::stats::ReadingSessionRecord;
use cosmic_core::models::{BookRecord, SeriesRecord};
use cosmic_core::preferences::default_preferences;
use cosmic_core::repositories::surreal_repo::write;
use cosmic_core::services::tracker_service::Trackers;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Arc;
use surrealdb::engine::local::Db;
use surrealdb::Surreal;

/// A reader's view of one book or series. Everything is optional: only what the
/// reader touched is stored.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemState {
    #[serde(default)]
    pub item: String,
    #[serde(default)]
    pub read: Option<bool>,
    #[serde(default)]
    pub reading: Option<bool>,
    #[serde(default)]
    pub last_page: Option<i64>,
    #[serde(default)]
    pub last_panel: Option<i64>,
    /// Length reported by the reader, for books whose pages depend on the
    /// screen, such as EPUBs.
    #[serde(default)]
    pub page_count: Option<i64>,
    #[serde(default)]
    pub favorite: Option<bool>,
    #[serde(default)]
    pub note: Option<i64>,
    #[serde(default)]
    pub updated_at: Option<String>,
    /// When the position or the status last changed, by the reader's clock.
    #[serde(default)]
    pub progress_at: Option<String>,
}

impl ItemState {
    /// Whether the position was changed after `at`.
    pub fn progressed_since(&self, at: DateTime<Utc>) -> bool {
        self.progress_at
            .as_deref()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .is_some_and(|t| t > at)
    }

    pub fn apply_to_book(&self, book: &mut BookRecord) {
        book.read = self.read.unwrap_or(false);
        book.reading = self.reading.unwrap_or(false) && !book.read;
        book.unread = !book.read && !book.reading;
        book.favorite = self.favorite.unwrap_or(false);
        book.note = self.note;
        book.last_page = self.last_page.unwrap_or(0);
        book.last_panel = self.last_panel;
        if book.page_count == 0 {
            book.page_count = self.page_count.unwrap_or(0);
        }
    }

    pub fn apply_to_series(&self, series: &mut SeriesRecord) {
        series.favorite = self.favorite.unwrap_or(false);
        series.note = self.note;
    }
}

/// The three statuses the screens offer.
pub fn status_fields(status: &str) -> Option<Value> {
    match status {
        "read" => Some(json!({ "read": true, "reading": false })),
        "reading" => Some(json!({ "read": false, "reading": true })),
        "unread" => {
            Some(json!({ "read": false, "reading": false, "last_page": 0, "last_panel": null }))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub uid: String,
    pub book_id: String,
    pub page: i64,
}

pub struct Reading {
    db: Surreal<Db>,
    trackers: Arc<Trackers>,
}

impl Reading {
    const TABLES: [&'static str; 4] = [
        "reader_item",
        "reader_bookmark",
        "reader_session",
        "reader_config",
    ];

    pub async fn open(db: Surreal<Db>, trackers: Arc<Trackers>) -> Result<Self> {
        for table in Self::TABLES {
            db.query(format!(
                "DEFINE TABLE IF NOT EXISTS {table} SCHEMALESS;
                 DEFINE INDEX IF NOT EXISTS idx_{table}_user ON TABLE {table} COLUMNS user;"
            ))
            .await?
            .check()?;
        }
        Ok(Self { db, trackers })
    }

    async fn write(&self, sql: &str, vars: Value) -> Result<()> {
        let vars: Vec<_> = vars.as_object().into_iter().flatten().collect();
        let vars: Vec<_> = vars
            .iter()
            .map(|(k, v)| (k.as_str(), (*v).clone()))
            .collect();
        Ok(write(&self.db, sql, &vars).await?)
    }

    pub async fn states(&self, user: &str) -> Result<HashMap<String, ItemState>> {
        let states: Vec<ItemState> = self
            .db
            .query("SELECT * OMIT id, user FROM reader_item WHERE user = $user")
            .bind(("user", user.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(states.into_iter().map(|s| (s.item.clone(), s)).collect())
    }

    pub async fn state(&self, user: &str, item: &str) -> Result<ItemState> {
        let states: Vec<ItemState> = self
            .db
            .query("SELECT * OMIT id, user FROM type::thing('reader_item', [$user, $item])")
            .bind(("user", user.to_string()))
            .bind(("item", item.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(states.into_iter().next().unwrap_or_default())
    }

    /// Changes some fields of a reader's state, leaving the others alone.
    pub async fn update(&self, user: &str, item: &str, fields: Value) -> Result<()> {
        // Anything that does not fit would make the whole table unreadable.
        serde_json::from_value::<ItemState>(fields.clone())
            .map_err(|e| crate::error::Error::invalid(e.to_string()))?;
        let finished = fields["read"] == json!(true);
        let mut data = fields;
        data["user"] = json!(user);
        data["item"] = json!(item);
        data["updated_at"] = json!(Utc::now().to_rfc3339());
        self.write(
            "UPSERT type::thing('reader_item', [$user, $item]) MERGE $data",
            json!({ "user": user, "item": item, "data": data }),
        )
        .await?;
        if finished {
            self.trackers.finished(user, item).await?;
        }
        Ok(())
    }

    /// Two copies of a book become one: those who only read the other keep
    /// what they did.
    pub async fn merge(&self, from: &str, into: &str) -> Result<()> {
        self.write(
            "BEGIN;
             FOR $state IN (SELECT * OMIT id FROM reader_item WHERE item = $from) {
                 LET $target = type::thing('reader_item', [$state.user, $into]);
                 IF !record::exists($target) {
                     UPSERT $target CONTENT object::from_entries(
                         array::concat(object::entries($state), [['item', $into]]));
                 };
             };
             UPDATE reader_bookmark SET book_id = $into WHERE book_id = $from;
             COMMIT;",
            json!({ "from": from, "into": into }),
        )
        .await
    }

    /// Moves a reader to a share of a book, from 0 to 1, as devices with their
    /// own pages report it. Newer positions win.
    pub async fn reached(
        &self,
        user: &str,
        item: &str,
        share: f64,
        page_count: i64,
        finished: bool,
        at: DateTime<Utc>,
    ) -> Result<()> {
        let current = self.state(user, item).await?;
        if current.progressed_since(at) {
            return Ok(());
        }
        // Without pages of their own, books are counted in hundredths.
        let count = match (page_count, current.page_count) {
            (count, _) if count > 1 => count,
            (_, Some(count)) if count > 1 => count,
            _ => 101,
        };
        let page = (share.clamp(0.0, 1.0) * (count - 1) as f64).round() as i64;
        let mut fields = json!({
            "last_page": page,
            "last_panel": null,
            "page_count": count,
            "progress_at": at.to_rfc3339(),
        });
        if finished {
            fields["read"] = json!(true);
            fields["reading"] = json!(false);
        } else if page > 0 && current.read != Some(true) {
            fields["reading"] = json!(true);
        }
        self.update(user, item, fields).await
    }

    pub async fn bookmarks(&self, user: &str) -> Result<Vec<Bookmark>> {
        Ok(self
            .db
            .query("SELECT * OMIT id, user FROM reader_bookmark WHERE user = $user ORDER BY page")
            .bind(("user", user.to_string()))
            .await?
            .check()?
            .take(0)?)
    }

    pub async fn add_bookmark(&self, user: &str, book_id: &str, page: i64) -> Result<()> {
        let uid = crate::random_hex::<10>();
        let data = json!({ "uid": uid, "user": user, "book_id": book_id, "page": page });
        self.write(
            "CREATE type::thing('reader_bookmark', $uid) CONTENT $data",
            json!({ "uid": uid, "data": data }),
        )
        .await
    }

    pub async fn delete_bookmark(&self, user: &str, uid: &str) -> Result<()> {
        self.write(
            "DELETE reader_bookmark WHERE user = $user AND uid = $uid",
            json!({ "user": user, "uid": uid }),
        )
        .await
    }

    pub async fn save_session(&self, user: &str, session: &ReadingSessionRecord) -> Result<()> {
        let mut data = serde_json::to_value(session)?;
        data["user"] = json!(user);
        self.write(
            "UPSERT type::thing('reader_session', [$user, $id]) CONTENT $data",
            json!({ "user": user, "id": session.session_id, "data": data }),
        )
        .await
    }

    pub async fn sessions(&self, user: &str) -> Result<Vec<ReadingSessionRecord>> {
        Ok(self
            .db
            .query("SELECT * OMIT id, user FROM reader_session WHERE user = $user")
            .bind(("user", user.to_string()))
            .await?
            .check()?
            .take(0)?)
    }

    pub async fn clear_sessions(&self, user: &str) -> Result<()> {
        self.write(
            "DELETE reader_session WHERE user = $user",
            json!({ "user": user }),
        )
        .await
    }

    pub async fn config(&self, user: &str) -> Result<Map<String, Value>> {
        let found: Vec<Value> = self
            .db
            .query("SELECT VALUE config FROM type::thing('reader_config', $user)")
            .bind(("user", user.to_string()))
            .await?
            .check()?
            .take(0)?;
        // Kept as text: preferences belong to the client, not to the database.
        let config = found.first().and_then(Value::as_str);
        let own: Map<String, Value> = config
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        // The screens expect every preference to be there.
        let mut all = match default_preferences() {
            Value::Object(all) => all,
            _ => Map::new(),
        };
        all.extend(own);
        Ok(all)
    }

    pub async fn save_config(&self, user: &str, config: &Map<String, Value>) -> Result<()> {
        self.write(
            "UPSERT type::thing('reader_config', $user) CONTENT { user: $user, config: $config }",
            json!({ "user": user, "config": serde_json::to_string(config)? }),
        )
        .await
    }

    /// Forgets everything about a reader.
    pub async fn delete_user(&self, user: &str) -> Result<()> {
        for table in Self::TABLES {
            self.write(
                &format!("DELETE {table} WHERE user = $user"),
                json!({ "user": user }),
            )
            .await?;
        }
        Ok(())
    }

    /// Forgets everything about a book or series that left the library.
    pub async fn delete_item(&self, item: &str) -> Result<()> {
        self.write(
            "DELETE reader_item WHERE item = $item; DELETE reader_bookmark WHERE book_id = $item;",
            json!({ "item": item }),
        )
        .await
    }
}
