//! Turns folders and files into series and books. Shared by the app's library
//! scan and the server's.

use crate::models::{BookRecord, SeriesRecord};
use crate::providers::provider_trait::Provider;
use crate::providers::registry::get_provider;
use crate::providers::{ApiCredentials, ProviderKind, SearchCandidate};
use crate::repositories::surreal_repo::SurrealRepo;
use crate::services::archive_service;
use crate::services::local_metadata_service::{
    extract_local_metadata, extract_local_series_metadata,
};
use anyhow::Result;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tracing::{debug, error, info};

/// Below this score a provider result is considered unrelated.
const MIN_MATCH_SCORE: f64 = 0.3;

/// Asks every provider for `name` and returns the closest series, if any is
/// close enough.
pub async fn best_series_match(
    name: &str,
    creds: &ApiCredentials,
) -> Option<(Arc<dyn Provider>, SearchCandidate)> {
    let mut best: Option<SearchCandidate> = None;
    for provider in crate::providers::searchable_series_providers() {
        let Ok(candidates) = provider.search_series(name, None, creds).await else {
            continue;
        };
        debug!(
            "[scan] {} returned {} candidates for {}",
            provider.kind().name(),
            candidates.len(),
            name
        );
        for mut candidate in candidates {
            candidate.confidence_score = calculate_series_match_score(name, &candidate.title);
            if best
                .as_ref()
                .is_none_or(|b| candidate.confidence_score > b.confidence_score)
            {
                best = Some(candidate);
            }
        }
    }
    let best = best.filter(|b| b.confidence_score > MIN_MATCH_SCORE)?;
    debug!(
        "[scan] MATCH: '{}' from {} (score: {:.3})",
        best.title,
        best.provider_id.name(),
        best.confidence_score
    );
    Some((get_provider(best.provider_id)?, best))
}

/// Describes the series held by `folder` without saving it: from the best
/// provider match, or from the files themselves when nothing matches or
/// `local_only` is set.
pub async fn build_series_for_folder(
    folder: &Path,
    local_only: bool,
    creds: &ApiCredentials,
) -> Result<SeriesRecord> {
    let folder_path = folder.to_string_lossy().to_string();
    let name = folder_name(folder);
    if !local_only {
        if let Some((provider, candidate)) = best_series_match(&name, creds).await {
            let mut record = provider
                .build_series_record_from_id(&candidate.external_id, &folder_path, creds)
                .await?;
            record.path = folder_path;
            complete_from_candidate(&mut record, &candidate);
            return Ok(record);
        }
    }
    Ok(local_series(folder).await)
}

/// Some providers only describe books: asked for a series, they return one named
/// after its id. What their search said about it is better.
fn complete_from_candidate(record: &mut SeriesRecord, candidate: &SearchCandidate) {
    let blank = |v: &Option<String>| v.as_deref().is_none_or(|v| v.trim().is_empty());
    if record.title.trim().is_empty() || record.title == candidate.external_id {
        record.title = candidate.title.clone();
    }
    if blank(&record.cover_url) {
        record.cover_url = candidate.cover_url.clone();
    }
    if blank(&record.description) {
        record.description = candidate.description.clone();
    }
    if blank(&record.start_date) {
        record.start_date = candidate.year.map(|y| y.to_string());
    }
}

/// Describes the series held by `folder` from the files alone.
pub async fn local_series(folder: &Path) -> SeriesRecord {
    let owned = folder.to_path_buf();
    let local = tokio::task::spawn_blocking(move || extract_local_series_metadata(&owned))
        .await
        .unwrap_or_default();
    SeriesRecord {
        external_id: format!("manual_{}", rand::random::<u32>()),
        provider_id: ProviderKind::Manual.id(),
        provider_name: ProviderKind::Manual.name().into(),
        title: local.series_title.unwrap_or_else(|| folder_name(folder)),
        description: local.description,
        genres: local.genres,
        start_date: local.year,
        path: folder.to_string_lossy().to_string(),
        ..Default::default()
    }
}

fn folder_name(folder: &Path) -> String {
    folder
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string()
}

/// How well a provider result fits a folder name, from 0 to 1.
pub fn calculate_series_match_score(search_name: &str, candidate_title: &str) -> f64 {
    let search_lower = search_name.to_lowercase();
    let candidate_lower = candidate_title.to_lowercase();

    if search_lower == candidate_lower {
        return 1.0;
    }

    if candidate_lower.contains(&search_lower) {
        let length_ratio = search_lower.len() as f64 / candidate_lower.len() as f64;
        return 0.8 * length_ratio.max(0.5);
    }

    if search_lower.contains(&candidate_lower) {
        return 0.7;
    }

    let search_words: Vec<&str> = search_lower.split_whitespace().collect();
    let candidate_words: Vec<&str> = candidate_lower.split_whitespace().collect();

    if search_words.is_empty() || candidate_words.is_empty() {
        return 0.0;
    }

    let mut matching_words = 0;
    for search_word in &search_words {
        if candidate_words
            .iter()
            .any(|cw| cw.contains(search_word) || search_word.contains(cw))
        {
            matching_words += 1;
        }
    }

    let overlap_score = matching_words as f64 / search_words.len() as f64;
    overlap_score * 0.6
}

/// Adds every new book directly inside `folder_path` to `series`.
pub async fn scan_books_in_folder(folder_path: &str, series: &SeriesRecord, repo: &SurrealRepo) {
    let entries = match std::fs::read_dir(folder_path) {
        Ok(e) => e,
        Err(e) => {
            error!("[scan] Failed to read directory {}: {}", folder_path, e);
            return;
        }
    };
    if series.id.is_none() {
        error!("[scan] Series has no ID: {}", series.title);
        return;
    }

    let mut books_created = 0;
    for entry in entries.flatten() {
        let entry_path = entry.path();
        if !crate::utils::is_valid_book_entry(&entry_path) {
            continue;
        }
        let file_path = entry_path.to_string_lossy().to_string();
        if matches!(repo.get_books_by_path(&file_path).await, Ok(known) if !known.is_empty()) {
            continue;
        }
        match import_book(repo, &entry_path, Some(series)).await {
            Ok(_) => books_created += 1,
            Err(e) => error!("[scan] Failed to create book {}: {}", file_path, e),
        }
    }
    info!(
        "[scan] Created {} books for series: {}",
        books_created, series.title
    );
}

/// Adds one book file (or folder of images) to the library, described by the
/// metadata found inside it, and saves its cover.
pub async fn import_book(
    repo: &SurrealRepo,
    path: &Path,
    series: Option<&SeriesRecord>,
) -> Result<BookRecord> {
    let stem = if path.is_dir() {
        path.file_name()
    } else {
        path.file_stem()
    };
    let file_name = stem
        .and_then(|n| n.to_str())
        .unwrap_or("Unknown")
        .to_string();
    let owned = path.to_path_buf();
    let local = tokio::task::spawn_blocking(move || extract_local_metadata(&owned)).await?;
    let (provider_id, provider_name) = match series {
        Some(s) => (s.provider_id, s.provider_name.clone()),
        None => (
            ProviderKind::Manual.id(),
            ProviderKind::Manual.name().to_string(),
        ),
    };

    let created = repo
        .create_book(BookRecord {
            external_id: format!("manual_book_{}", rand::random::<u32>()),
            provider_id,
            provider_name,
            series_id: series.and_then(|s| s.id.as_ref()).map(|id| id.to_string()),
            title: local.title.unwrap_or_else(|| file_name.clone()),
            issue_number: local
                .issue_number
                .or_else(|| extract_issue_number(&file_name).map(|n| n.to_string())),
            description: local.description,
            format: local.format,
            page_count: local.page_count.unwrap_or(0),
            path: path.to_string_lossy().to_string(),
            characters: local.characters,
            creators: local.creators,
            ..Default::default()
        })
        .await?;
    extract_and_save_book_cover(&created, path, repo).await;
    Ok(created)
}

async fn extract_and_save_book_cover(book: &BookRecord, entry_path: &Path, repo: &SurrealRepo) {
    let path = entry_path.to_string_lossy();
    if let Ok(image) = archive_service::extract_first_image_from_path(&path).await {
        save_book_cover(book, &image, repo).await;
    }
}

/// Makes `image` the cover of a book.
pub async fn save_book_cover(book: &BookRecord, image: &[u8], repo: &SurrealRepo) {
    let Some(id) = book.id.as_ref().map(|id| id.to_string()) else {
        return;
    };
    let filename = format!("fill_{}", id.replace(':', "_"));
    let Ok(path) = archive_service::save_image_bytes_to_disk(image, &repo.covers_dir, &filename)
    else {
        return;
    };
    let fields = HashMap::from([("cover_url".to_string(), Value::String(path))]);
    if let Err(e) = repo.update_book_fields(&id, fields).await {
        error!("[scan] Failed to save cover for book {}: {}", id, e);
    }
}

pub fn extract_issue_number(filename: &str) -> Option<i32> {
    let patterns = [
        r"#(\d+)",        // Spider-Man #23
        r"\s(\d+)\.",     // Spider-Man 23.cbz
        r"\s(\d+)\s",     // Spider-Man 23 (something)
        r"v\d+\s#?(\d+)", // Spider-Man v2 #23
        r"-(\d+)\.",      // Spider-Man-23.cbz
        r"\s(\d{1,4})$",  // Spider-Man 23 (the extension is already gone)
    ];

    for pattern in &patterns {
        if let Ok(re) = Regex::new(pattern) {
            if let Some(caps) = re.captures(filename) {
                if let Some(num_str) = caps.get(1) {
                    if let Ok(num) = num_str.as_str().parse::<i32>() {
                        return Some(num);
                    }
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_named_after_its_id_takes_the_name_that_was_found() {
        let candidate = SearchCandidate {
            provider_id: ProviderKind::OpenLibrary,
            external_id: "OL1W".into(),
            title: "Saga".into(),
            description: None,
            cover_url: Some("https://covers.example/1.jpg".into()),
            year: Some(2012),
            page_count: None,
            authors: None,
            confidence_score: 1.0,
            metadata: Value::Null,
        };
        let mut bare = SeriesRecord {
            title: "OL1W".into(),
            ..Default::default()
        };
        complete_from_candidate(&mut bare, &candidate);
        assert_eq!(bare.title, "Saga");
        assert_eq!(bare.cover_url, candidate.cover_url);
        assert_eq!(bare.start_date.as_deref(), Some("2012"));

        let mut full = SeriesRecord {
            title: "Saga (2012)".into(),
            cover_url: Some("own.jpg".into()),
            ..Default::default()
        };
        complete_from_candidate(&mut full, &candidate);
        assert_eq!(full.title, "Saga (2012)");
        assert_eq!(full.cover_url.as_deref(), Some("own.jpg"));
    }

    #[test]
    fn issue_numbers_are_read_from_file_names() {
        assert_eq!(extract_issue_number("Spider-Man #23"), Some(23));
        assert_eq!(extract_issue_number("Saga 01"), Some(1));
        assert_eq!(extract_issue_number("Saga 07 (2013)"), Some(7));
        assert_eq!(extract_issue_number("One Shot"), None);
    }

    #[test]
    fn closer_titles_score_higher() {
        let exact = calculate_series_match_score("Saga", "saga");
        let longer = calculate_series_match_score("Saga", "Saga of the Swamp Thing");
        let other = calculate_series_match_score("Saga", "Berserk");
        assert_eq!(exact, 1.0);
        assert!(exact > longer && longer > other);
        assert_eq!(other, 0.0);
    }
}
