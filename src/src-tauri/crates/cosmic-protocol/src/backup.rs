//! Backups: everything a library knows, except the files of its books.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Backup {
    /// Name of its file.
    pub name: String,
    pub made_at: String,
    pub version: String,
    pub size: u64,
    /// How many records of each kind it holds.
    pub counts: BTreeMap<String, u64>,
    /// Where its libraries were.
    pub folders: Vec<String>,
}

/// A folder that is elsewhere now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MovedFolder {
    pub from: String,
    pub to: String,
}
