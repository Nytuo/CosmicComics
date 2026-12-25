//! The words found on the pages of comics.

use serde::{Deserialize, Serialize};

/// A bubble or a caption. The place is in shares of the page.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TextBlock {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PageText {
    /// Name of the language data the page was read with, like `eng`.
    pub lang: String,
    pub blocks: Vec<TextBlock>,
}

/// The pages of a book that were read, from 0.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Coverage {
    pub book_id: String,
    pub pages: Vec<usize>,
}

/// A bubble that holds the words searched for.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TextMatch {
    pub book_id: String,
    pub page: usize,
    pub block: TextBlock,
}
