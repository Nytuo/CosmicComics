//! Services that keep track of what one reads.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum TrackerService {
    #[default]
    Anilist,
    Myanimelist,
    Kitsu,
    Mangaupdates,
    Shikimori,
    Mangabaka,
}

impl TrackerService {
    pub const ALL: &'static [Self] = &[
        Self::Anilist,
        Self::Myanimelist,
        Self::Kitsu,
        Self::Mangaupdates,
        Self::Shikimori,
        Self::Mangabaka,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Anilist => "AniList",
            Self::Myanimelist => "MyAnimeList",
            Self::Kitsu => "Kitsu",
            Self::Mangaupdates => "MangaUpdates",
            Self::Shikimori => "Shikimori",
            Self::Mangabaka => "MangaBaka",
        }
    }
}

/// A reader's account on a service.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrackerAccount {
    pub service: TrackerService,
    pub name: String,
    /// Why nothing is sent any more.
    pub error: Option<String>,
}

/// A series as a service knows it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrackerMatch {
    pub id: String,
    pub title: String,
}

/// What a series of the library is on a service.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrackerLink {
    pub service: TrackerService,
    /// Empty when it is not tracked there.
    pub media: String,
    pub title: String,
    /// Its page there.
    pub page: Option<String>,
    /// Nothing was chosen yet: it is looked for when a book is finished.
    pub automatic: bool,
}
