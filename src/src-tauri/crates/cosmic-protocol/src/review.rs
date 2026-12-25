//! What a reader thinks of a book or series, beyond its stars.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A written review and the answers it was built from. The stars stay with the
/// item: they can be given without a review.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Review {
    /// `book:…` or `series:…`.
    pub item: String,
    #[serde(default)]
    pub text: String,
    /// The text tells what happens in the story.
    #[serde(default)]
    pub spoiler: bool,
    /// The questions that were asked: `comic`, `manga` or `novel`.
    #[serde(default)]
    pub kind: String,
    /// Question → chosen answer, 0 being the best. Skipped ones are absent.
    #[serde(default)]
    pub answers: BTreeMap<String, u8>,
    /// What the answers add up to, from 0 to 100.
    #[serde(default)]
    pub score: Option<f64>,
    #[serde(default)]
    pub updated_at: String,
}
