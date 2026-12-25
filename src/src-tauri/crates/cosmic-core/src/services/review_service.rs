//! The reviews readers write.

use crate::repositories::surreal_repo::write;
use anyhow::{bail, Result};
use cosmic_protocol::review::Review;
use serde_json::json;
use surrealdb::engine::local::Db;
use surrealdb::Surreal;

const MAX_TEXT: usize = 20_000;
const MAX_ANSWERS: usize = 50;

pub struct Reviews {
    db: Surreal<Db>,
}

impl Reviews {
    pub async fn open(db: Surreal<Db>) -> Result<Self> {
        db.query("DEFINE TABLE IF NOT EXISTS reader_review SCHEMALESS")
            .await?
            .check()?;
        Ok(Self { db })
    }

    /// The reader's reviews, of one item or of all of them, newest first.
    pub async fn all(&self, reader: &str, item: Option<&str>) -> Result<Vec<Review>> {
        // Kept as text: names of questions must not become names of fields.
        let found: Vec<String> = self
            .db
            .query(
                "SELECT VALUE review FROM (
                     SELECT review, updated_at FROM reader_review
                     WHERE reader = $reader AND ($item IS NONE OR item = $item)
                     ORDER BY updated_at DESC
                 )",
            )
            .bind(("reader", reader.to_string()))
            .bind(("item", item.map(str::to_string)))
            .await?
            .check()?
            .take(0)?;
        Ok(found
            .iter()
            .filter_map(|text| serde_json::from_str(text).ok())
            .collect())
    }

    /// Replaces the review of an item. One that says nothing removes it.
    pub async fn save(&self, reader: &str, review: Review) -> Result<Review> {
        if !review.item.starts_with("book:") && !review.item.starts_with("series:") {
            bail!("Only books and series can be reviewed");
        }
        if review.answers.len() > MAX_ANSWERS || review.answers.keys().any(|k| k.len() > 40) {
            bail!("This review has too many answers");
        }
        let review = Review {
            text: review.text.trim().chars().take(MAX_TEXT).collect(),
            kind: review.kind.chars().take(20).collect(),
            score: review
                .score
                .filter(|s| s.is_finite())
                .map(|s| s.clamp(0.0, 100.0)),
            updated_at: chrono::Utc::now().to_rfc3339(),
            ..review
        };
        if review.text.is_empty() && review.answers.is_empty() {
            self.delete(reader, &review.item).await?;
            return Ok(review);
        }
        let record = json!({
            "reader": reader,
            "item": review.item,
            "updated_at": review.updated_at,
            "review": serde_json::to_string(&review)?,
        });
        write(
            &self.db,
            "UPSERT type::thing('reader_review', [$reader, $item]) CONTENT $record",
            &[
                ("reader", json!(reader)),
                ("item", json!(review.item)),
                ("record", record),
            ],
        )
        .await?;
        Ok(review)
    }

    pub async fn delete(&self, reader: &str, item: &str) -> Result<()> {
        let sql = "DELETE type::thing('reader_review', [$reader, $item])";
        let vars = [("reader", json!(reader)), ("item", json!(item))];
        Ok(write(&self.db, sql, &vars).await?)
    }

    pub async fn delete_reader(&self, reader: &str) -> Result<()> {
        let sql = "DELETE reader_review WHERE reader = $reader";
        Ok(write(&self.db, sql, &[("reader", json!(reader))]).await?)
    }

    /// Forgets the reviews of an item that left the library.
    pub async fn delete_item(&self, item: &str) -> Result<()> {
        let sql = "DELETE reader_review WHERE item = $item";
        Ok(write(&self.db, sql, &[("item", json!(item))]).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::surreal_repo::SurrealRepo;

    #[tokio::test]
    async fn a_reader_has_one_review_of_each_item() {
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(&dir.path().to_string_lossy())
            .await
            .unwrap();
        let reviews = Reviews::open(repo.db().clone()).await.unwrap();
        let mut review = Review {
            item: "book:b".into(),
            text: " Lovely art. ".into(),
            kind: "comic".into(),
            answers: [("art".to_string(), 0)].into(),
            score: Some(400.0),
            ..Default::default()
        };
        reviews.save("ann", review.clone()).await.unwrap();
        review.text = "Lovely art, thin story.".into();
        reviews.save("ann", review.clone()).await.unwrap();
        review.text = "No.".into();
        reviews.save("bob", review.clone()).await.unwrap();

        let of_ann = reviews.all("ann", None).await.unwrap();
        assert_eq!(of_ann.len(), 1);
        assert_eq!(of_ann[0].text, "Lovely art, thin story.");
        assert_eq!(of_ann[0].score, Some(100.0));
        assert_eq!(of_ann[0].answers["art"], 0);
        assert!(reviews.all("ann", Some("book:c")).await.unwrap().is_empty());

        // Nothing left to say.
        review.text.clear();
        review.answers.clear();
        reviews.save("ann", review.clone()).await.unwrap();
        assert!(reviews.all("ann", None).await.unwrap().is_empty());
        assert_eq!(reviews.all("bob", None).await.unwrap().len(), 1);

        review.item = "scan_path:x".into();
        assert!(reviews.save("bob", review).await.is_err());
    }
}
