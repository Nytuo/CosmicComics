//! Highlights and notes readers leave in books.

use crate::repositories::surreal_repo::write;
use anyhow::{bail, Result};
use cosmic_protocol::annotation::Annotation;
use serde::{Deserialize, Serialize};
use serde_json::json;
use surrealdb::engine::local::Db;
use surrealdb::Surreal;

const PREFIX: &str = "annotation:";
const MAX_TEXT: usize = 20_000;
const MAX_PLACE: usize = 2_000;
const MAX_PER_BOOK: usize = 5_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stored {
    reader: String,
    #[serde(flatten)]
    annotation: Annotation,
}

pub struct Annotations {
    db: Surreal<Db>,
}

/// Name of the record: two readers never meet, whatever ids they send.
fn key(reader: &str, id: &str) -> Result<String> {
    let name = id.strip_prefix(PREFIX).unwrap_or_default();
    if name.is_empty() || name.len() > 64 || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
        bail!("This is not the id of an annotation");
    }
    Ok(format!("{reader}_{name}"))
}

fn cut(text: &str, length: usize) -> String {
    text.trim().chars().take(length).collect()
}

impl Annotations {
    pub async fn open(db: Surreal<Db>) -> Result<Self> {
        db.query("DEFINE TABLE IF NOT EXISTS reader_annotation SCHEMALESS")
            .await?
            .check()?;
        Ok(Self { db })
    }

    /// The reader's annotations, in one book or in all of them.
    pub async fn all(&self, reader: &str, book: Option<&str>) -> Result<Vec<Annotation>> {
        let found: Vec<Stored> = self
            .db
            .query(
                "SELECT *, annotation_id AS id FROM reader_annotation
                 WHERE reader = $reader AND ($book IS NONE OR book_id = $book)
                 ORDER BY created_at",
            )
            .bind(("reader", reader.to_string()))
            .bind(("book", book.map(str::to_string)))
            .await?
            .check()?
            .take(0)?;
        Ok(found.into_iter().map(|s| s.annotation).collect())
    }

    /// Adds an annotation, or replaces the one with its id.
    pub async fn save(&self, reader: &str, annotation: Annotation) -> Result<Annotation> {
        let key = key(reader, &annotation.id)?;
        if annotation.place.is_empty() || annotation.place.len() > MAX_PLACE {
            bail!("This place in the book cannot be marked");
        }
        let others = self.all(reader, Some(&annotation.book_id)).await?;
        if others.len() >= MAX_PER_BOOK && others.iter().all(|o| o.id != annotation.id) {
            bail!("A book holds at most {MAX_PER_BOOK} annotations");
        }
        let created_at = match chrono::DateTime::parse_from_rfc3339(&annotation.created_at) {
            Ok(_) => annotation.created_at.clone(),
            Err(_) => chrono::Utc::now().to_rfc3339(),
        };
        let annotation = Annotation {
            quote: cut(&annotation.quote, MAX_TEXT),
            text: cut(&annotation.text, MAX_TEXT),
            color: cut(&annotation.color, 20),
            chapter: cut(&annotation.chapter, 300),
            created_at,
            ..annotation
        };
        let mut record = serde_json::to_value(&annotation)?;
        // `id` is the database's own.
        record["annotation_id"] = record["id"].take();
        record["reader"] = json!(reader);
        if let Some(record) = record.as_object_mut() {
            record.remove("id");
        }
        write(
            &self.db,
            "UPSERT type::thing('reader_annotation', $key) CONTENT $record",
            &[("key", json!(key)), ("record", record)],
        )
        .await?;
        Ok(annotation)
    }

    pub async fn delete(&self, reader: &str, id: &str) -> Result<()> {
        let sql = "DELETE type::thing('reader_annotation', $key)";
        Ok(write(&self.db, sql, &[("key", json!(key(reader, id)?))]).await?)
    }

    pub async fn delete_reader(&self, reader: &str) -> Result<()> {
        let sql = "DELETE reader_annotation WHERE reader = $reader";
        Ok(write(&self.db, sql, &[("reader", json!(reader))]).await?)
    }

    /// Forgets the annotations of a book that left the library.
    pub async fn delete_book(&self, book: &str) -> Result<()> {
        let sql = "DELETE reader_annotation WHERE book_id = $book";
        Ok(write(&self.db, sql, &[("book", json!(book))]).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::surreal_repo::SurrealRepo;

    #[tokio::test]
    async fn readers_keep_their_annotations_to_themselves() {
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(&dir.path().to_string_lossy())
            .await
            .unwrap();
        let notes = Annotations::open(repo.db().clone()).await.unwrap();
        let mut note = Annotation {
            id: "annotation:a1".into(),
            book_id: "book:b".into(),
            place: "epubcfi(/6/2!/4/2,/1:0,/1:5)".into(),
            quote: "Hello".into(),
            ..Default::default()
        };
        notes.save("ann", note.clone()).await.unwrap();
        note.text = "A greeting".into();
        notes.save("ann", note.clone()).await.unwrap();
        note.quote = "Mine".into();
        notes.save("bob", note.clone()).await.unwrap();

        let of_ann = notes.all("ann", Some("book:b")).await.unwrap();
        assert_eq!(of_ann.len(), 1);
        assert_eq!(
            (&*of_ann[0].quote, &*of_ann[0].text),
            ("Hello", "A greeting")
        );
        assert_eq!(of_ann[0].id, "annotation:a1");
        assert!(notes.all("ann", Some("book:c")).await.unwrap().is_empty());

        notes.delete("ann", "annotation:a1").await.unwrap();
        assert!(notes.all("ann", None).await.unwrap().is_empty());
        assert_eq!(notes.all("bob", None).await.unwrap().len(), 1);
        note.id = "annotation:../x".into();
        assert!(notes.save("bob", note).await.is_err());
    }
}
