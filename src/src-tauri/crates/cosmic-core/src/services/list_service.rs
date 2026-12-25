//! Collections, reading lists and saved filters, and the ComicRack `.cbl` files
//! reading lists are shared as.

use crate::models::{BookRecord, SeriesRecord};
use crate::repositories::surreal_repo::write;
use anyhow::{anyhow, bail, Result};
use cosmic_protocol::list::{BookList, ListDraft, ListEntry};
use quick_xml::escape::escape;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use surrealdb::engine::local::Db;
use surrealdb::Surreal;

const MAX_NAME: usize = 200;
const MAX_ENTRIES: usize = 20_000;
const MAX_FILTER_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stored {
    uid: String,
    owner: String,
    name: String,
    description: String,
    ordered: bool,
    public: bool,
    #[serde(default)]
    kobo: bool,
    #[serde(default)]
    want: bool,
    /// Kept as text: the database has nothing to look up in them.
    entries: String,
    filter: Option<String>,
    updated_at: String,
}

impl Stored {
    fn view(self, reader: &str, moderator: bool) -> BookList {
        BookList {
            id: format!("list:{}", self.uid),
            mine: moderator || self.owner == reader,
            entries: serde_json::from_str(&self.entries).unwrap_or_default(),
            filter: self.filter.and_then(|f| serde_json::from_str(&f).ok()),
            name: self.name,
            description: self.description,
            ordered: self.ordered,
            public: self.public,
            kobo: self.kobo,
            want: self.want,
            updated_at: self.updated_at,
        }
    }
}

pub struct Lists {
    db: Surreal<Db>,
}

fn uid_of(id: &str) -> &str {
    id.strip_prefix("list:").unwrap_or(id)
}

impl Lists {
    pub async fn open(db: Surreal<Db>) -> Result<Self> {
        db.query("DEFINE TABLE IF NOT EXISTS book_list SCHEMALESS")
            .await?
            .check()?;
        Ok(Self { db })
    }

    async fn stored(&self) -> Result<Vec<Stored>> {
        Ok(self
            .db
            .query("SELECT * OMIT id FROM book_list")
            .await?
            .check()?
            .take(0)?)
    }

    /// The reader's own lists, and those others share.
    pub async fn all(&self, reader: &str, moderator: bool) -> Result<Vec<BookList>> {
        let mut lists: Vec<BookList> = self
            .stored()
            .await?
            .into_iter()
            .filter(|l| l.owner == reader || l.public)
            .map(|l| l.view(reader, moderator))
            .collect();
        lists.sort_by_key(|l| l.name.to_lowercase());
        Ok(lists)
    }

    async fn wanted(&self, reader: &str) -> Result<Option<Stored>> {
        let mut lists = self.stored().await?.into_iter();
        Ok(lists.find(|l| l.want && l.owner == reader))
    }

    async fn changeable(&self, id: &str, reader: &str, moderator: bool) -> Result<Stored> {
        self.stored()
            .await?
            .into_iter()
            .find(|l| l.uid == uid_of(id))
            .filter(|l| l.owner == reader || moderator && l.public)
            .ok_or_else(|| anyhow!("This list does not exist, or belongs to someone else"))
    }

    /// Creates or replaces a list, and returns it.
    pub async fn save(&self, reader: &str, moderator: bool, draft: ListDraft) -> Result<BookList> {
        let name = draft.name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME {
            bail!("Give the list a name of 1 to {MAX_NAME} characters");
        }
        if draft.entries.len() > MAX_ENTRIES {
            bail!("A list holds at most {MAX_ENTRIES} books");
        }
        let filter = draft.filter.as_ref().map(Value::to_string);
        if filter.as_ref().is_some_and(|f| f.len() > MAX_FILTER_BYTES) {
            bail!("This filter is too long");
        }
        let (uid, owner) = match &draft.id {
            Some(id) => {
                let stored = self.changeable(id, reader, moderator).await?;
                (stored.uid, stored.owner)
            }
            // Two devices may both think they are the first to want a book.
            None if draft.want && self.wanted(reader).await?.is_some() => {
                bail!("There already is a list of what you want to read")
            }
            None => (
                format!("{:020x}", rand::random::<u128>() >> 48),
                reader.to_string(),
            ),
        };
        let stored = Stored {
            uid: uid.clone(),
            owner,
            name: name.into(),
            description: draft.description.trim().chars().take(5000).collect(),
            ordered: draft.ordered,
            public: draft.public,
            kobo: draft.kobo,
            want: draft.want,
            entries: serde_json::to_string(&draft.entries)?,
            filter,
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        write(
            &self.db,
            "UPSERT type::thing('book_list', $uid) CONTENT $list",
            &[
                ("uid", json!(uid)),
                ("list", serde_json::to_value(&stored)?),
            ],
        )
        .await?;
        Ok(stored.view(reader, moderator))
    }

    pub async fn delete(&self, reader: &str, moderator: bool, id: &str) -> Result<()> {
        let uid = self.changeable(id, reader, moderator).await?.uid;
        let sql = "DELETE type::thing('book_list', $uid)";
        Ok(write(&self.db, sql, &[("uid", json!(uid))]).await?)
    }

    /// Forgets the lists of a reader who left.
    pub async fn delete_owner(&self, owner: &str) -> Result<()> {
        let sql = "DELETE book_list WHERE owner = $owner";
        Ok(write(&self.db, sql, &[("owner", json!(owner))]).await?)
    }
}

// --- Finding the books a list names ---

/// The books of a library, by series and number.
#[derive(Default)]
pub struct Shelf {
    books: HashMap<(String, String), Vec<(String, Option<i32>)>>,
}

fn year_of(text: &str) -> Option<i32> {
    let digits: String = text
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|y| (1800..2200).contains(y))
}

/// "The Amazing Spider-Man (2018)" and "amazing spider man" are one title. The
/// year in brackets is returned aside.
fn plain_title(title: &str) -> (String, Option<i32>) {
    let (title, year) = match title.rsplit_once('(') {
        Some((before, inside)) if year_of(inside).is_some() => (before, year_of(inside)),
        _ => (title, None),
    };
    let words: Vec<String> = title
        .to_lowercase()
        .replace(['\'', '’', '.'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !matches!(*w, "" | "the" | "and"))
        .map(str::to_string)
        .collect();
    (words.join(" "), year)
}

/// "007", "7" and "7.0" are one number.
fn plain_number(number: &str) -> String {
    let number = number.trim().trim_start_matches('#').to_lowercase();
    match number.parse::<f64>() {
        Ok(value) => value.to_string(),
        Err(_) => number,
    }
}

impl Shelf {
    pub fn new(books: &[BookRecord], series: &[SeriesRecord]) -> Self {
        let titles: HashMap<String, (String, Option<i32>)> = series
            .iter()
            .filter_map(|s| {
                let (title, year) = plain_title(&s.title);
                let year = year.or_else(|| s.start_date.as_deref().and_then(year_of));
                Some((s.id.as_ref()?.to_string(), (title, year)))
            })
            .collect();
        let mut shelf = Self::default();
        for book in books.iter().filter(|b| !b.path.is_empty()) {
            let (Some(id), Some(number)) = (&book.id, &book.issue_number) else {
                continue;
            };
            let Some((title, year)) = book.series_id.as_ref().and_then(|s| titles.get(s)) else {
                continue;
            };
            shelf
                .books
                .entry((title.clone(), plain_number(number)))
                .or_default()
                .push((id.to_string(), *year));
        }
        shelf
    }

    fn find(&self, entry: &ListEntry) -> Option<String> {
        let (title, in_title) = plain_title(&entry.series);
        let found = self.books.get(&(title, plain_number(&entry.number)))?;
        let wanted = year_of(&entry.volume).or(in_title);
        // Series restart under the same name: with both years known, they
        // have to agree. Sources differ by a year at times.
        let gap = |year: &Option<i32>| match (wanted, year) {
            (Some(a), Some(b)) => (a - b).abs(),
            _ => 1,
        };
        found
            .iter()
            .filter(|(_, year)| gap(year) <= 1)
            .min_by_key(|(_, year)| gap(year))
            .map(|(id, _)| id.clone())
    }

    /// Links the entries whose book has arrived since the list was made.
    pub fn complete(&self, entries: &mut [ListEntry]) {
        for entry in entries.iter_mut().filter(|e| e.item.is_none()) {
            if !entry.number.is_empty() {
                entry.item = self.find(entry);
            }
        }
    }
}

// --- ComicRack reading lists ---

#[derive(Deserialize)]
#[serde(rename = "ReadingList")]
struct Cbl {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "Books", default)]
    books: CblBooks,
}

#[derive(Default, Deserialize)]
struct CblBooks {
    #[serde(rename = "Book", default)]
    books: Vec<CblBook>,
}

#[derive(Deserialize)]
struct CblBook {
    #[serde(rename = "@Series", default)]
    series: String,
    #[serde(rename = "@Number", default)]
    number: String,
    #[serde(rename = "@Volume", default)]
    volume: String,
    #[serde(rename = "@Year", default)]
    year: String,
}

pub fn read_cbl(content: &str) -> Result<ListDraft> {
    let content = content.trim_start_matches('\u{feff}');
    let cbl: Cbl = quick_xml::de::from_str(content)
        .map_err(|e| anyhow!("This file is not a reading list: {e}"))?;
    let entries: Vec<ListEntry> = cbl
        .books
        .books
        .into_iter()
        .filter(|b| !b.series.trim().is_empty())
        .map(|b| ListEntry {
            item: None,
            series: b.series.trim().into(),
            number: b.number.trim().into(),
            volume: b.volume.trim().into(),
            year: b.year.trim().into(),
        })
        .collect();
    if entries.is_empty() {
        bail!("This reading list names no book");
    }
    Ok(ListDraft {
        name: match cbl.name.trim() {
            "" => "Reading list".into(),
            name => name.chars().take(MAX_NAME).collect(),
        },
        ordered: true,
        entries,
        ..Default::default()
    })
}

pub fn write_cbl(name: &str, entries: &[ListEntry]) -> String {
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ReadingList>\n  <Name>{}</Name>\n  <Books>\n",
        escape(name)
    );
    for entry in entries.iter().filter(|e| !e.series.is_empty()) {
        xml.push_str(&format!(
            "    <Book Series=\"{}\" Number=\"{}\" Volume=\"{}\" Year=\"{}\" />\n",
            escape(&entry.series),
            escape(&entry.number),
            escape(&entry.volume),
            escape(&entry.year),
        ));
    }
    xml.push_str("  </Books>\n  <Matchers />\n</ReadingList>\n");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::surreal_repo::SurrealRepo;
    use surrealdb::RecordId;

    const CBL: &str = r#"<?xml version="1.0"?>
<ReadingList xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <Name>Court of Owls</Name>
  <Books>
    <Book Series="Batman" Number="1" Volume="2011" Year="2011"><Id>x</Id></Book>
    <Book Series="Batman &amp; Robin" Number="002" Volume="2011" Year="2011" />
    <Book Series="The Amazing Spider-Man" Number="1.5" Volume="" Year="" />
  </Books>
  <Matchers />
</ReadingList>"#;

    fn series(id: &str, title: &str, start: Option<&str>) -> SeriesRecord {
        SeriesRecord {
            id: Some(RecordId::from_table_key("series", id)),
            title: title.into(),
            start_date: start.map(str::to_string),
            ..Default::default()
        }
    }

    fn book(id: &str, series: &str, number: &str) -> BookRecord {
        BookRecord {
            id: Some(RecordId::from_table_key("book", id)),
            path: format!("/{id}.cbz"),
            issue_number: Some(number.into()),
            series_id: Some(format!("series:{series}")),
            ..Default::default()
        }
    }

    #[test]
    fn reading_lists_find_their_books() {
        let shelf = Shelf::new(
            &[
                book("old1", "old", "1"),
                book("new1", "new", "01"),
                book("asm", "asm", "1.50"),
            ],
            &[
                series("old", "Batman", Some("1940-04-25")),
                series("new", "Batman (2011)", None),
                series("asm", "Amazing Spider Man", None),
            ],
        );
        let mut list = read_cbl(CBL).unwrap();
        assert_eq!((list.name.as_str(), list.ordered), ("Court of Owls", true));
        shelf.complete(&mut list.entries);
        let items: Vec<_> = list.entries.iter().map(|e| e.item.as_deref()).collect();
        assert_eq!(items, [Some("book:new1"), None, Some("book:asm")]);

        // Another run of the same title is not the right book.
        list.entries[0].item = None;
        list.entries[0].volume = "2016".into();
        shelf.complete(&mut list.entries);
        assert_eq!(list.entries[0].item, None);
    }

    #[test]
    fn reading_lists_survive_a_round_trip() {
        let list = read_cbl(CBL).unwrap();
        let again = read_cbl(&write_cbl("A & B", &list.entries)).unwrap();
        assert_eq!(
            (again.name.as_str(), again.entries),
            ("A & B", list.entries)
        );
        assert!(read_cbl("<html></html>").is_err());
        assert!(read_cbl("not xml").is_err());
    }

    #[tokio::test]
    async fn lists_belong_to_their_reader() {
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(&dir.path().to_string_lossy())
            .await
            .unwrap();
        let lists = Lists::open(repo.db().clone()).await.unwrap();
        let mut draft = read_cbl(CBL).unwrap();
        let saved = lists.save("ada", false, draft.clone()).await.unwrap();
        assert!(lists.all("bob", false).await.unwrap().is_empty());
        assert!(lists.delete("bob", true, &saved.id).await.is_err());

        draft.id = Some(saved.id.clone());
        draft.public = true;
        draft.name = "Owls".into();
        lists.save("ada", false, draft.clone()).await.unwrap();
        let seen = lists.all("bob", false).await.unwrap();
        assert_eq!((seen[0].name.as_str(), seen[0].mine), ("Owls", false));
        assert_eq!(seen[0].entries.len(), 3);
        assert!(lists.save("bob", false, draft.clone()).await.is_err());
        // Someone has to be able to clean up what everyone sees.
        lists.delete("boss", true, &saved.id).await.unwrap();
        assert!(lists.all("ada", false).await.unwrap().is_empty());

        draft.id = None;
        draft.name = "  ".into();
        assert!(lists.save("ada", false, draft).await.is_err());
    }
}
