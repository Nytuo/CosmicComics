//! Filling the library from the metadata providers.

use crate::models::BookRecord;
use crate::providers::provider_trait::Provider;
use crate::providers::registry::get_provider;
use crate::providers::{ApiCredentials, ProviderKind};
use crate::repositories::surreal_repo::SurrealRepo;
use crate::services::archive_service;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tracing::error;

fn provider(kind: ProviderKind) -> Result<Arc<dyn Provider>> {
    get_provider(kind).ok_or_else(|| anyhow!("{} is not available", kind.name()))
}

/// Fetches an item again from the provider it is matched with.
pub async fn refresh(
    repo: &SurrealRepo,
    kind: ProviderKind,
    item_type: &str,
    id: &str,
    creds: &ApiCredentials,
) -> Result<()> {
    let provider = provider(kind)?;
    match item_type {
        "book" => provider.refresh_book_meta_surreal(repo, id, creds).await,
        "series" => provider.refresh_series_meta_surreal(repo, id, creds).await,
        other => bail!("Invalid item_type: {other}"),
    }
}

/// Adds a book known to a provider, without a file.
pub async fn insert_book(
    repo: &SurrealRepo,
    kind: ProviderKind,
    external_id: &str,
    creds: &ApiCredentials,
) -> Result<BookRecord> {
    let inserted = provider(kind)?
        .insert_book_surreal(repo, external_id, "", None, creds)
        .await?;
    Ok(repo
        .get_book_by_external_id(external_id, kind.id())
        .await?
        .unwrap_or(inserted))
}

/// Gives a cover to every book that has none on disk: the one its provider
/// links to, or its first page.
pub async fn fill_blank_images(repo: &SurrealRepo) -> Result<()> {
    let covers_dir = repo.covers_dir.clone();
    let books = repo.get_all_books().await?;

    for book in &books {
        let cover = book.cover_url.as_deref().unwrap_or("");
        if !cover.is_empty() && (cover.starts_with('/') || cover.starts_with("data:")) {
            continue;
        }
        if !cover.is_empty() && (cover.starts_with("http://") || cover.starts_with("https://")) {
            let id_str = book.id.as_ref().map(|v| v.to_string()).unwrap_or_default();
            let filename = format!("fill_{}", id_str.replace(':', "_"));
            match archive_service::download_image_to_disk(cover, &covers_dir, &filename).await {
                Ok(path) => {
                    let mut fields = HashMap::new();
                    fields.insert("cover_url".into(), Value::String(path));
                    let _ = repo.update_book_fields(&id_str, fields).await;
                }
                Err(e) => {
                    error!("Failed to download cover for {}: {}", id_str, e);
                }
            }
            continue;
        }
        if !book.path.is_empty() && Path::new(&book.path).exists() {
            let id_str = book.id.as_ref().map(|v| v.to_string()).unwrap_or_default();
            if let Ok(img_data) = archive_service::extract_first_image_from_path(&book.path).await {
                let filename = format!("fill_{}", id_str.replace(':', "_"));
                if let Ok(path) =
                    archive_service::save_image_bytes_to_disk(&img_data, &covers_dir, &filename)
                {
                    let mut fields = HashMap::new();
                    fields.insert("cover_url".into(), Value::String(path));
                    let _ = repo.update_book_fields(&id_str, fields).await;
                }
            }
        }
    }
    Ok(())
}
