//! Lists readers make: collections, reading lists and saved filters.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One place in a list. The words stay next to the item, so that an issue which
/// is not in the library (yet) keeps its place.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ListEntry {
    /// `book:…` or `series:…`.
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub series: String,
    #[serde(default)]
    pub number: String,
    /// Year the series started, as reading lists name volumes.
    #[serde(default)]
    pub volume: String,
    #[serde(default)]
    pub year: String,
}

/// What a reader saves.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListDraft {
    /// Missing for a new list.
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// A reading list has an order, a collection has none.
    #[serde(default)]
    pub ordered: bool,
    /// Shown to the other readers of the server.
    #[serde(default)]
    pub public: bool,
    /// Sent to the owner's Kobo e-reader.
    #[serde(default)]
    pub kobo: bool,
    /// What the reader wants to read next. Each reader has one such list.
    #[serde(default)]
    pub want: bool,
    #[serde(default)]
    pub entries: Vec<ListEntry>,
    /// Conditions of a smart list, which only the screens understand. Such a
    /// list has no entries of its own.
    #[serde(default)]
    pub filter: Option<Value>,
}

/// A list as a reader sees it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookList {
    pub id: String,
    pub name: String,
    pub description: String,
    pub ordered: bool,
    pub public: bool,
    /// Whether this reader may change it.
    pub mine: bool,
    #[serde(default)]
    pub kobo: bool,
    #[serde(default)]
    pub want: bool,
    pub entries: Vec<ListEntry>,
    pub filter: Option<Value>,
    pub updated_at: String,
}
