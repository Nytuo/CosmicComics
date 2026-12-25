//! What is said on the pages of comics, and where.
//!
//! Devices read the words in the pictures; this keeps them to search in.

use crate::repositories::surreal_repo::write;
use anyhow::{bail, Result};
use cosmic_protocol::text::{Coverage, PageText, TextBlock, TextMatch};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use surrealdb::engine::local::Db;
use surrealdb::Surreal;

const MAX_BLOCKS: usize = 300;
const MAX_TEXT: usize = 5_000;
const MAX_PAGE: usize = 100_000;
const MAX_FOUND: usize = 200;

pub struct Texts {
    db: Surreal<Db>,
}

#[derive(Deserialize)]
struct Stored {
    book_id: String,
    page: usize,
    lang: String,
    blocks: Vec<TextBlock>,
}

/// Scripts written without spaces, where a line break means nothing.
fn spaceless(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

/// Text as it is compared: lettering is in capitals and cut anywhere.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // A word cut at the end of a line.
    for c in text.replace("-\n", "").to_lowercase().chars() {
        if c.is_alphanumeric() {
            let joined = spaceless(c) && out.trim_end().ends_with(spaceless);
            if joined {
                out.truncate(out.trim_end().len());
            }
            out.push(c);
        } else if !matches!(c, '\'' | '’') && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

impl Texts {
    pub async fn open(db: Surreal<Db>) -> Result<Self> {
        db.query(
            "DEFINE TABLE IF NOT EXISTS page_text SCHEMALESS;
             DEFINE INDEX IF NOT EXISTS page_text_book ON page_text FIELDS book_id",
        )
        .await?
        .check()?;
        Ok(Self { db })
    }

    /// Keeps the words of a page, in place of those it had.
    pub async fn save(&self, book: &str, page: usize, text: PageText) -> Result<()> {
        if page > MAX_PAGE || text.blocks.len() > MAX_BLOCKS || text.lang.len() > 20 {
            bail!("This page has too much text");
        }
        if text.blocks.iter().any(|b| b.text.len() > MAX_TEXT) {
            bail!("This page has too much text");
        }
        let words: Vec<String> = text.blocks.iter().map(|b| plain(&b.text)).collect();
        let record = json!({
            "book_id": book,
            "page": page,
            "lang": text.lang,
            "blocks": text.blocks,
            "plain": words.join("\n"),
        });
        let key = format!("{}_{page}", book.trim_start_matches("book:"));
        write(
            &self.db,
            "UPSERT type::thing('page_text', $key) CONTENT $record",
            &[("key", json!(key)), ("record", record)],
        )
        .await?;
        Ok(())
    }

    pub async fn page(&self, book: &str, page: usize) -> Result<Option<PageText>> {
        let found: Vec<Stored> = self
            .db
            .query("SELECT * FROM page_text WHERE book_id = $book AND page = $page")
            .bind(("book", book.to_string()))
            .bind(("page", page))
            .await?
            .check()?
            .take(0)?;
        Ok(found.into_iter().next().map(|s| PageText {
            lang: s.lang,
            blocks: s.blocks,
        }))
    }

    pub async fn coverage(&self) -> Result<Vec<Coverage>> {
        #[derive(Deserialize)]
        struct Row {
            book_id: String,
            page: usize,
        }
        let rows: Vec<Row> = self
            .db
            .query("SELECT book_id, page FROM page_text ORDER BY page")
            .await?
            .check()?
            .take(0)?;
        let mut books: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for row in rows {
            books.entry(row.book_id).or_default().push(row.page);
        }
        Ok(books
            .into_iter()
            .map(|(book_id, pages)| Coverage { book_id, pages })
            .collect())
    }

    /// The bubbles that say `query`, in the books `allowed` lets through.
    pub async fn search(
        &self,
        query: &str,
        allowed: impl Fn(&str) -> bool,
    ) -> Result<Vec<TextMatch>> {
        let query = plain(query);
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let pages: Vec<Stored> = self
            .db
            .query(
                "SELECT * FROM page_text WHERE string::contains(plain, $query)
                 ORDER BY book_id, page",
            )
            .bind(("query", query.clone()))
            .await?
            .check()?
            .take(0)?;
        Ok(pages
            .into_iter()
            .filter(|p| allowed(&p.book_id))
            .flat_map(|p| {
                let (book_id, page) = (p.book_id, p.page);
                p.blocks.into_iter().map(move |block| TextMatch {
                    book_id: book_id.clone(),
                    page,
                    block,
                })
            })
            .filter(|m| plain(&m.block.text).contains(&query))
            .take(MAX_FOUND)
            .collect())
    }

    /// The pages of a book already read, with their language.
    pub async fn languages(&self, book: &str) -> Result<BTreeMap<usize, String>> {
        #[derive(Deserialize)]
        struct Row {
            page: usize,
            lang: String,
        }
        let rows: Vec<Row> = self
            .db
            .query("SELECT page, lang FROM page_text WHERE book_id = $book")
            .bind(("book", book.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(rows.into_iter().map(|r| (r.page, r.lang)).collect())
    }

    /// Forgets a book that left the library.
    pub async fn delete_book(&self, book: &str) -> Result<()> {
        let sql = "DELETE page_text WHERE book_id = $book";
        Ok(write(&self.db, sql, &[("book", json!(book))]).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::surreal_repo::SurrealRepo;

    fn page(lang: &str, texts: &[&str]) -> PageText {
        let block = |text: &&str| TextBlock {
            w: 0.5,
            h: 0.1,
            text: text.to_string(),
            ..Default::default()
        };
        PageText {
            lang: lang.into(),
            blocks: texts.iter().map(block).collect(),
        }
    }

    #[tokio::test]
    async fn dialogue_is_found_however_it_was_lettered() {
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(&dir.path().to_string_lossy())
            .await
            .unwrap();
        let texts = Texts::open(repo.db().clone()).await.unwrap();
        let first = page("eng", &["WITH GREAT\nPOWER...", "I DON'T\nUNDER-\nSTAND!"]);
        texts.save("book:a", 3, first.clone()).await.unwrap();
        let manga = page("jpn_vert", &["お前はもう\n死んでいる"]);
        texts.save("book:b", 0, manga).await.unwrap();

        let found = |q: &'static str| {
            let texts = &texts;
            async move { texts.search(q, |_| true).await.unwrap() }
        };
        let power = found("great power").await;
        assert_eq!((power.len(), power[0].page), (1, 3));
        assert_eq!(power[0].block, first.blocks[0]);
        assert_eq!(found("I dont understand").await.len(), 1);
        assert_eq!(found("もう死んで").await[0].book_id, "book:b");
        // Not across two bubbles, and not for nothing.
        assert!(found("power I").await.is_empty());
        assert!(found("?!").await.is_empty());
        let hidden = texts.search("great", |book| book != "book:a").await;
        assert!(hidden.unwrap().is_empty());

        // Read again, a page replaces what it had.
        texts
            .save("book:a", 3, page("eng", &["Nothing"]))
            .await
            .unwrap();
        assert!(found("great power").await.is_empty());
        assert_eq!(texts.page("book:a", 3).await.unwrap().unwrap().lang, "eng");
        assert_eq!(texts.page("book:a", 4).await.unwrap(), None);
        assert_eq!(texts.coverage().await.unwrap()[0].pages, [3]);
        texts.delete_book("book:a").await.unwrap();
        assert_eq!(texts.coverage().await.unwrap().len(), 1);
    }
}
