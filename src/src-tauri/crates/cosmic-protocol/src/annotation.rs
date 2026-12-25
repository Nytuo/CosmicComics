//! What readers mark in the text of a book.

use serde::{Deserialize, Serialize};

/// A highlight, with or without a note. The client chooses the id, so that one
/// made offline can be sent twice.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Annotation {
    /// `annotation:` and a random name.
    pub id: String,
    pub book_id: String,
    /// Place in the book, as an EPUB CFI.
    pub place: String,
    /// The words that are marked.
    pub quote: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub color: String,
    /// Title of the chapter, to show the notes without the book.
    #[serde(default)]
    pub chapter: String,
    #[serde(default)]
    pub created_at: String,
}
