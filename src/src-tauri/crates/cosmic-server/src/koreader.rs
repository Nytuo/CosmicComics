//! Progress sync for KOReader, which names books by a digest of their content
//! rather than by an identifier.

use crate::catalog::Catalog;
use crate::error::Result;
use chrono::{DateTime, Utc};
use cosmic_core::models::BookRecord;
use cosmic_core::repositories::surreal_repo::{write, SurrealRepo};
use cosmic_protocol::account::User;
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, Instant};
use surrealdb::engine::local::Db;
use surrealdb::Surreal;
use tokio::sync::Mutex;

/// How long the digests of the library are taken for complete.
const INDEX_AGE: Duration = Duration::from_secs(10 * 60);

/// A position as KOReader sends it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub document: String,
    /// A page number from 1, or a place in the text of a reflowable book.
    pub progress: String,
    /// From 0 to 1.
    pub percentage: f64,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    book: String,
    /// Path, size and date of the file the digests are of.
    version: String,
    content: String,
    name: String,
}

pub struct Koreader {
    db: Surreal<Db>,
    indexed: Mutex<Option<Instant>>,
}

pub fn md5_hex(text: &str) -> String {
    hex::encode(Md5::digest(text.as_bytes()))
}

/// KOReader's digest: twelve samples of 1 KiB, each four times farther.
fn content_digest(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut digest = Md5::new();
    let mut sample = Vec::with_capacity(1024);
    // Its first shift is negative, which on the Lua it runs on means offset 0.
    let offsets = std::iter::once(0).chain((0..=10).map(|i| 1024u64 << (2 * i)));
    for offset in offsets {
        file.seek(SeekFrom::Start(offset))?;
        sample.clear();
        if file.by_ref().take(1024).read_to_end(&mut sample)? == 0 {
            break;
        }
        digest.update(&sample);
    }
    Ok(hex::encode(digest.finalize()))
}

fn version_of(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let modified = meta.modified().ok()?;
    let modified = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!(
        "{}:{}:{}",
        path.display(),
        meta.len(),
        modified.as_secs()
    ))
}

impl Koreader {
    pub async fn open(db: Surreal<Db>) -> Result<Self> {
        db.query(
            "DEFINE TABLE IF NOT EXISTS koreader_position SCHEMALESS;
             DEFINE TABLE IF NOT EXISTS koreader_book SCHEMALESS;",
        )
        .await?
        .check()?;
        Ok(Self {
            db,
            indexed: Mutex::default(),
        })
    }

    pub async fn save(&self, user: &str, position: &Position) -> Result<()> {
        let sql = "UPSERT type::thing('koreader_position', [$user, $document]) CONTENT $data";
        let mut data = serde_json::to_value(position)?;
        data["user"] = json!(user);
        let vars = [
            ("user", json!(user)),
            ("document", json!(position.document)),
            ("data", data),
        ];
        Ok(write(&self.db, sql, &vars).await?)
    }

    pub async fn position(&self, user: &str, document: &str) -> Result<Option<Position>> {
        let found: Vec<Position> = self
            .db
            .query(
                "SELECT * OMIT id, user FROM type::thing('koreader_position', [$user, $document])",
            )
            .bind(("user", user.to_string()))
            .bind(("document", document.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(found.into_iter().next())
    }

    pub async fn delete_user(&self, user: &str) -> Result<()> {
        let sql = "DELETE koreader_position WHERE user = $user";
        Ok(write(&self.db, sql, &[("user", json!(user))]).await?)
    }

    async fn known(&self) -> Result<Vec<Known>> {
        Ok(self
            .db
            .query("SELECT * OMIT id FROM koreader_book")
            .await?
            .check()?
            .take(0)?)
    }

    /// Reads the digests of the files that are new or changed.
    async fn index(&self, repo: &SurrealRepo) -> Result<()> {
        let mut indexed = self.indexed.lock().await;
        if indexed.is_some_and(|at| at.elapsed() < INDEX_AGE) {
            return Ok(());
        }
        let mut known: HashMap<String, Known> = self
            .known()
            .await?
            .into_iter()
            .map(|k| (k.book.clone(), k))
            .collect();
        let files: Vec<(String, String)> = repo
            .get_all_books()
            .await?
            .into_iter()
            .filter(|b| !b.path.is_empty())
            .map(|b| (crate::catalog::record_id(&b.id), b.path))
            .collect();
        let (fresh, gone) = tokio::task::spawn_blocking(move || {
            let mut fresh = Vec::new();
            for (book, path) in files {
                let path = Path::new(&path);
                let Some(version) = version_of(path) else {
                    continue;
                };
                if known.remove(&book).is_some_and(|k| k.version == version) {
                    continue;
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if let Ok(content) = content_digest(path) {
                    fresh.push(Known {
                        name: md5_hex(&name),
                        book,
                        version,
                        content,
                    });
                }
            }
            (fresh, known.into_keys().collect::<Vec<_>>())
        })
        .await?;
        for one in fresh {
            let sql = "UPSERT type::thing('koreader_book', $book) CONTENT $data";
            let vars = [
                ("book", json!(one.book)),
                ("data", serde_json::to_value(&one)?),
            ];
            write(&self.db, sql, &vars).await?;
        }
        for book in gone {
            let sql = "DELETE type::thing('koreader_book', $book)";
            write(&self.db, sql, &[("book", json!(book))]).await?;
        }
        *indexed = Some(Instant::now());
        Ok(())
    }

    /// The book a digest names, among those the reader may open.
    pub async fn book(
        &self,
        catalog: &Catalog,
        repo: &SurrealRepo,
        user: &User,
        document: &str,
    ) -> Result<Option<(String, BookRecord)>> {
        for attempt in 0..2 {
            for known in self.known().await? {
                if known.content != document && known.name != document {
                    continue;
                }
                if let Ok((book, _)) = catalog.stored_book(user, &known.book).await {
                    return Ok(Some((known.book, book)));
                }
            }
            if attempt == 0 {
                self.index(repo).await?;
            }
        }
        Ok(None)
    }
}

/// When a position was reached. A device whose clock is wrong is not trusted,
/// so this is the time the server received it.
pub fn reached_at(position: &Position) -> DateTime<Utc> {
    DateTime::from_timestamp(position.timestamp, 0).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digests_sample_the_file_like_koreader() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.cbz");
        let bytes: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let mut expected = bytes[..1024].to_vec();
        expected.extend(&bytes[1024..2048]);
        expected.extend(&bytes[4096..5000]);
        assert_eq!(
            content_digest(&file).unwrap(),
            hex::encode(Md5::digest(&expected))
        );
    }
}
