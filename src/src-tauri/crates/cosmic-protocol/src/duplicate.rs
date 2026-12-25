//! Books the library has twice, and pages that come back in many books.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DuplicateBook {
    pub id: String,
    pub file: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DuplicateGroup {
    /// Byte for byte the same file. Otherwise, the same issue of a series.
    pub identical: bool,
    pub books: Vec<DuplicateBook>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PagePlace {
    pub id: String,
    pub page: usize,
}

/// The same picture in several books, such as an advertisement.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepeatedPage {
    pub key: String,
    /// The picture in small, as a `data:` address.
    pub preview: String,
    pub places: Vec<PagePlace>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Duplicates {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// When the search ended, or nothing if there was none.
    pub searched_at: Option<String>,
    pub groups: Vec<DuplicateGroup>,
    pub pages: Vec<RepeatedPage>,
}

/// What became of the books one asked to change.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Cleaned {
    pub changed: usize,
    pub errors: Vec<String>,
}
