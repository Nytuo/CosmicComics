//! What each library command does. By the time one gets here, the caller's role
//! has been checked; which books they may touch is checked here.

use crate::catalog::{record_id, Catalog};
use crate::error::{Error, Result};
use crate::oidc::Purpose;
use crate::pages::is_ebook;
use crate::reading::status_fields;
use crate::state::AppState;
use chrono::{DateTime, Utc};
use cosmic_core::models::stats::ReadingSessionRecord;
use cosmic_core::models::{build_field_schema, BookRecord, DisplayBook, SeriesRecord};
use cosmic_core::providers::credentials::all_credential_definitions;
use cosmic_core::providers::registry::get_provider;
use cosmic_core::providers::ProviderKind;
use cosmic_core::services::duplicate_service::{remove_pages, trash_folder};
use cosmic_core::services::list_service::{read_cbl, write_cbl, Shelf};
use cosmic_core::services::metron_service::{self, MetronCredentials};
use cosmic_core::services::panel_service;
use cosmic_core::services::stats_service::{
    compute, parse_time, SourceFilter, StatBook, StatsFilter, StatsInput,
};
use cosmic_core::services::translate_service::Translator;
use cosmic_core::services::year_service::year_in_comics;
use cosmic_core::services::{
    anilist_service, googlebooks_service, marvel_service, metadata_service, openlibrary_service,
};
use cosmic_protocol::account::{OidcLink, User};
use cosmic_protocol::command::{Access, FieldsUpdate, FolderEntry, FolderListing, LibraryCommand};
use cosmic_protocol::duplicate::Cleaned;
use cosmic_protocol::list::BookList;
use cosmic_protocol::path::{page_name, Target, VirtualPath};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::path::{Path, PathBuf};

/// Fields that belong to the reader rather than to the book.
const READER_FIELDS: &[&str] = &["read", "reading", "unread", "favorite", "note", "last_page"];
/// Fields only the server decides. The editor sends them back unchanged.
const SERVER_FIELDS: &[&str] = &[
    "id",
    "path",
    "series_id",
    "created_at",
    "updated_at",
    "extra.missing",
    "extra.file_size",
];
const MAX_SESSION_SECS: i64 = 24 * 3600;
const MAX_CONFIG_BYTES: usize = 256 * 1024;

pub struct Caller<'a> {
    pub user: &'a User,
    /// Token of the session in use.
    pub session: &'a str,
}

fn done() -> Result<Value> {
    Ok(Value::Null)
}

fn answer(value: impl Serialize) -> Result<Value> {
    Ok(serde_json::to_value(value)?)
}

/// Errors of the metadata providers are shown as they are: "check your key" is
/// useful to the person who typed it.
fn provider_error(e: impl Display) -> Error {
    Error::Failed(e.to_string())
}

/// A book leaves the library, with all that readers did with it.
async fn forget_book(state: &AppState, id: &str) -> Result<()> {
    state.repo.delete_book(id).await?;
    state.reading.delete_item(id).await?;
    state.annotations.delete_book(id).await?;
    state.texts.delete_book(id).await?;
    state.reviews.delete_item(id).await?;
    state.duplicates.forget_book(id);
    Ok(())
}

async fn remove_duplicates(state: &AppState, keep: &str, remove: Vec<String>) -> Result<Cleaned> {
    let mut cleaned = Cleaned::default();
    for id in remove {
        let Some(book) = state.repo.get_book_by_id(&id).await? else {
            continue;
        };
        let (path, trash) = (book.path.clone(), state.trash.clone());
        let moved =
            tokio::task::spawn_blocking(move || trash_folder(trash)(Path::new(&path))).await?;
        if let Err(e) = moved {
            cleaned.errors.push(format!("{}: {e:#}", book.title));
            continue;
        }
        state.reading.merge(&id, keep).await?;
        forget_book(state, &id).await?;
        cleaned.changed += 1;
    }
    Ok(cleaned)
}

async fn remove_repeated(state: &AppState, keys: Vec<String>) -> Result<Cleaned> {
    let keys: HashSet<String> = keys.into_iter().collect();
    let mut cleaned = Cleaned::default();
    for id in state.duplicates.books_with(&keys) {
        let Some(book) = state.repo.get_book_by_id(&id).await? else {
            continue;
        };
        let (path, trash, gone) = (book.path.clone(), state.trash.clone(), keys.clone());
        let removed = tokio::task::spawn_blocking(move || {
            let path = Path::new(&path);
            let result = remove_pages(path, &gone, &*trash_folder(trash))?;
            anyhow::Ok((result, std::fs::metadata(path)?.len()))
        });
        match removed.await? {
            Ok(((removed, left), size)) => {
                state.repo.renumber_pages(&id, &removed, left).await?;
                let size = HashMap::from([("extra.file_size".to_string(), json!(size))]);
                state.repo.update_book_fields(&id, size).await?;
                state.duplicates.pages_removed(&id, &keys, &removed);
                cleaned.changed += 1;
            }
            Err(e) => cleaned.errors.push(format!("{}: {e:#}", book.title)),
        }
    }
    Ok(cleaned)
}

fn allows(user: &User, access: Access) -> bool {
    match access {
        Access::Read => true,
        Access::Edit => user.can_edit || user.is_admin(),
        Access::Admin => user.is_admin(),
    }
}

pub async fn run(state: &AppState, caller: Caller<'_>, command: LibraryCommand) -> Result<Value> {
    use LibraryCommand as C;
    let user = caller.user;
    if !allows(user, command.access()) {
        return Err(Error::Forbidden);
    }
    let AppState {
        repo,
        reading,
        catalog,
        accounts,
        scanner,
        ..
    } = state;

    match command {
        // Browsing
        C::GetAllBooks {} => answer(catalog.books(user).await?),
        C::GetAllSeries {} => answer(catalog.series(user).await?),
        C::GetBookById { book_id } => answer(catalog.book(user, &book_id).await?),
        C::GetSeriesById { series_id } => {
            let id = record_id(&catalog.stored_series(user, &series_id).await?.id);
            let found = catalog.series(user).await?.into_iter().find(|s| s.id == id);
            answer(found.ok_or(Error::NotFound("Series"))?)
        }
        C::SearchBooks { query } => {
            let query = query.to_lowercase();
            answer(books_where(catalog, user, |b| b.title.to_lowercase().contains(&query)).await?)
        }
        C::GetBooksBySeries { series_id } => {
            answer(books_where(catalog, user, |b| b.series_id.as_ref() == Some(&series_id)).await?)
        }
        C::GetBooksByPath { path } => match target(&path) {
            Some(Target::Book { id, .. } | Target::Page { id, .. }) => {
                answer([catalog.book(user, &id).await?])
            }
            Some(Target::Series { id, .. }) => {
                let id = format!("series:{id}");
                answer(books_where(catalog, user, |b| b.series_id.as_ref() == Some(&id)).await?)
            }
            Some(Target::Library { .. }) => {
                let prefix = format!("{}/", path.trim_end_matches('/'));
                answer(books_where(catalog, user, |b| b.path.starts_with(&prefix)).await?)
            }
            _ => answer([(); 0]),
        },
        C::GetFieldSchema {
            provider_id,
            item_type,
        } => {
            let kind = ProviderKind::from_id(provider_id).unwrap_or(ProviderKind::Manual);
            answer(build_field_schema(kind, kind.name(), &item_type))
        }

        // Opening
        C::IsDirectory { path } => answer(match target(&path) {
            // Books open like a folder of images, except those the client
            // displays itself.
            Some(Target::Book { id, .. }) => !is_ebook(&catalog.file_of(user, &id).await?),
            Some(Target::Series { .. } | Target::Library { .. }) => true,
            _ => false,
        }),
        C::PathExists { path } => answer(match target(&path) {
            Some(Target::Book { id, .. }) => catalog.file_of(user, &id).await.is_ok(),
            Some(_) => true,
            None => false,
        }),
        C::ListImagesInDirectory { path } => {
            let Some(Target::Book { id, .. }) = target(&path) else {
                return Err(Error::NotFound("Book"));
            };
            let file = catalog.file_of(user, &id).await?;
            let count = state.pages.count(&file).await?;
            answer((0..count).map(page_name).collect::<Vec<_>>())
        }
        C::GetPanels { path, page, rtl } => {
            let Some(Target::Book { id, .. }) = target(&path) else {
                return Err(Error::NotFound("Book"));
            };
            let file = catalog.file_of(user, &id).await?;
            let panels = state.pages.panels(&file, page).await?;
            answer(panel_service::in_order(&panels, rtl))
        }
        C::GetFilesAndFoldersList { path } => {
            let Some(Target::Series { id, .. }) = target(&path) else {
                return answer([(); 0]);
            };
            let id = format!("series:{id}");
            let books = books_where(catalog, user, |b| b.series_id.as_ref() == Some(&id)).await?;
            answer(
                books
                    .into_iter()
                    .filter(|b| !b.path.is_empty())
                    .map(|b| {
                        let name = b.path.rsplit('/').next().unwrap_or_default().to_string();
                        json!({ "name": name, "path": b.path, "is_dir": false })
                    })
                    .collect::<Vec<_>>(),
            )
        }

        // What belongs to the reader
        C::UpdateReadingProgress {
            book_id,
            page_number,
            page_count,
            panel,
            at,
        } => {
            let id = known_book(catalog, user, &book_id).await?;
            let current = reading.state(&user.id, &id).await?;
            let at = moment(at.as_deref());
            if current.progressed_since(at) {
                return done();
            }
            let mut fields = json!({
                "last_page": page_number.max(0),
                "last_panel": panel,
                "progress_at": at.to_rfc3339(),
            });
            if let Some(count) = page_count.filter(|c| *c > 0) {
                fields["page_count"] = json!(count);
            }
            if page_number > 0 && current.read != Some(true) {
                fields["reading"] = json!(true);
            }
            reading.update(&user.id, &id, fields).await?;
            done()
        }
        C::UpdateBookStatusOne {
            set_to,
            book_id,
            at,
        } => {
            let mut status = status(&set_to)?;
            let id = known_book(catalog, user, &book_id).await?;
            let at = moment(at.as_deref());
            if reading.state(&user.id, &id).await?.progressed_since(at) {
                return done();
            }
            status["progress_at"] = json!(at.to_rfc3339());
            reading.update(&user.id, &id, status).await?;
            done()
        }
        C::UpdateBookStatusAll { payload } => {
            let status = status(&payload.set_to)?;
            for book in books_where(catalog, user, |b| b.title == payload.title).await? {
                reading.update(&user.id, &book.id, status.clone()).await?;
            }
            done()
        }
        C::UpdateSeriesStatus { set_to, series_id } => {
            let status = status(&set_to)?;
            for book in
                books_where(catalog, user, |b| b.series_id.as_ref() == Some(&series_id)).await?
            {
                reading.update(&user.id, &book.id, status.clone()).await?;
            }
            done()
        }
        C::ToggleFavorite { item_type, id } => {
            let id = known_item(catalog, user, &item_type, &id).await?;
            let favorite = reading.state(&user.id, &id).await?.favorite != Some(true);
            reading
                .update(&user.id, &id, json!({ "favorite": favorite }))
                .await?;
            answer(favorite)
        }
        C::UpdateRating {
            item_type,
            id,
            rating,
        } => {
            let id = known_item(catalog, user, &item_type, &id).await?;
            let note = rating.clamp(0, 5);
            reading
                .update(&user.id, &id, json!({ "note": note }))
                .await?;
            done()
        }
        C::GetReviews { item } => {
            let visible = visible_items(catalog, user).await?;
            let mut found = state.reviews.all(&user.id, item.as_deref()).await?;
            found.retain(|r| visible.contains(&r.item));
            answer(found)
        }
        C::SaveReview { mut review } => {
            let kind = review.item.split(':').next().unwrap_or_default();
            review.item = known_item(catalog, user, kind, &review.item).await?;
            let saved = state.reviews.save(&user.id, review).await;
            answer(saved.map_err(|e| Error::invalid(e.to_string()))?)
        }
        C::GetBookmarks { book_id } => {
            let books: HashMap<String, String> = catalog
                .books(user)
                .await?
                .into_iter()
                .map(|b| (b.id, b.path))
                .collect();
            answer(
                reading
                    .bookmarks(&user.id)
                    .await?
                    .into_iter()
                    .filter(|b| book_id.as_ref().is_none_or(|id| *id == b.book_id))
                    .filter_map(|b| {
                        let path = books.get(&b.book_id)?;
                        Some(json!({
                            "id": format!("bookmark:{}", b.uid),
                            "book_id": b.book_id,
                            "path": path,
                            "page": b.page,
                        }))
                    })
                    .collect::<Vec<_>>(),
            )
        }
        C::CreateBookmark { book_id, page } => {
            let id = known_book(catalog, user, &book_id).await?;
            reading.add_bookmark(&user.id, &id, page.max(0)).await?;
            done()
        }
        C::DeleteBookmark { bookmark_id } => {
            let uid = bookmark_id.trim_start_matches("bookmark:");
            reading.delete_bookmark(&user.id, uid).await?;
            done()
        }
        C::GetAnnotations { book_id } => {
            let books = catalog.books(user).await?;
            let mut found = state.annotations.all(&user.id, book_id.as_deref()).await?;
            found.retain(|a| books.iter().any(|b| b.id == a.book_id));
            answer(found)
        }
        C::SaveAnnotation { mut annotation } => {
            annotation.book_id = known_book(catalog, user, &annotation.book_id).await?;
            let saved = state.annotations.save(&user.id, annotation).await;
            answer(saved.map_err(|e| Error::invalid(e.to_string()))?)
        }
        C::DeleteAnnotation { annotation_id } => {
            let deleted = state.annotations.delete(&user.id, &annotation_id).await;
            deleted.map_err(|e| Error::invalid(e.to_string()))?;
            done()
        }
        C::GetPageText { book_id, page } => {
            let book = known_book(catalog, user, &book_id).await?;
            answer(state.texts.page(&book, page).await?)
        }
        C::SavePageText {
            book_id,
            page,
            text,
        } => {
            let book = known_book(catalog, user, &book_id).await?;
            let saved = state.texts.save(&book, page, text).await;
            saved.map_err(|e| Error::invalid(e.to_string()))?;
            done()
        }
        C::GetTextCoverage {} => {
            let visible = visible_books(catalog, user).await?;
            let mut coverage = state.texts.coverage().await?;
            coverage.retain(|c| visible.contains(&c.book_id));
            answer(coverage)
        }
        C::SearchText { query } => {
            let visible = visible_books(catalog, user).await?;
            answer(
                state
                    .texts
                    .search(&query, |book| visible.contains(book))
                    .await?,
            )
        }
        C::TranslateText { texts, to } => {
            let translator = Translator::from_stored(&repo.get_all_api_credentials().await?);
            answer(
                translator
                    .translate(&texts, &to)
                    .await
                    .map_err(provider_error)?,
            )
        }
        C::GetLists {} => answer(lists(state, user).await?),
        C::SaveList { list } => {
            let saved = state.lists.save(&user.id, user.is_admin(), list).await;
            answer(saved.map_err(|e| Error::invalid(e.to_string()))?)
        }
        C::DeleteList { list_id } => {
            let deleted = state.lists.delete(&user.id, user.is_admin(), &list_id);
            deleted.await.map_err(|e| Error::invalid(e.to_string()))?;
            done()
        }
        C::ImportCbl { content } => {
            let draft = read_cbl(&content).map_err(|e| Error::invalid(e.to_string()))?;
            let mut list = state.lists.save(&user.id, false, draft).await?;
            let (books, series) = catalog.records(user).await?;
            Shelf::new(&books, &series).complete(&mut list.entries);
            answer(list)
        }
        C::ExportCbl { list_id } => {
            let all = lists(state, user).await?;
            let list = all.into_iter().find(|l| l.id == list_id);
            let list = list.ok_or(Error::NotFound("List"))?;
            answer(write_cbl(&list.name, &list.entries))
        }
        C::StatsRecordSession { session } => {
            let session = valid_session(session)?;
            reading.save_session(&user.id, &session).await?;
            done()
        }
        C::StatsClearHistory {} => {
            reading.clear_sessions(&user.id).await?;
            done()
        }
        C::StatsGetOverview { offset_minutes, .. } => {
            let (books, series, sessions) = stats_data(state, user).await?;
            let input = StatsInput {
                books,
                local_series: series as i64,
                sessions,
                now: Utc::now(),
                offset_minutes: offset_minutes.clamp(-1440, 1440),
                warnings: Vec::new(),
            };
            answer(compute(
                input,
                &StatsFilter {
                    source: SourceFilter::All,
                    server_id: None,
                },
            ))
        }
        C::StatsGetYear {
            year,
            offset_minutes,
        } => {
            let (books, _, sessions) = stats_data(state, user).await?;
            answer(year_in_comics(
                &books,
                &sessions,
                year,
                offset_minutes.clamp(-1440, 1440),
            ))
        }
        C::StatsData {} => {
            let (books, series, sessions) = stats_data(state, user).await?;
            answer(json!({ "books": books, "series": series, "sessions": sessions }))
        }
        C::GetUserConfig {} => answer(reading.config(&user.id).await?),
        C::WriteUserConfig { config } => {
            if serde_json::to_string(&config)?.len() > MAX_CONFIG_BYTES {
                return Err(Error::invalid("These preferences are too large"));
            }
            reading.save_config(&user.id, &config).await?;
            done()
        }
        C::TrackerStatus {} => answer(state.trackers.status(&user.id).await?),
        C::TrackerBegin { service, client } => {
            let page = state.trackers.begin(&user.id, service, &client).await;
            answer(page.map_err(provider_error)?)
        }
        C::TrackerConnect {
            service,
            name,
            secret,
        } => {
            let connected = state.trackers.connect(&user.id, service, &name, &secret);
            answer(connected.await.map_err(provider_error)?)
        }
        C::TrackerDisconnect { service } => {
            state.trackers.disconnect(&user.id, service).await?;
            done()
        }
        C::TrackerLinks { series_id } => {
            let series = catalog.stored_series(user, &series_id).await?;
            answer(state.trackers.linked(&user.id, &series).await?)
        }
        C::TrackerSearch { service, query } => {
            let found = state.trackers.search(&user.id, service, &query).await;
            answer(found.map_err(provider_error)?)
        }
        C::TrackerLink {
            series_id,
            service,
            found,
        } => {
            let series = catalog.stored_series(user, &series_id).await?;
            let id = record_id(&series.id);
            let linked = state
                .trackers
                .link(&user.id, &id, service, found.as_ref())
                .await;
            linked.map_err(|e| Error::invalid(e.to_string()))?;
            state.trackers.finished(&user.id, &id).await?;
            done()
        }
        C::TrackerSendEverything {} => {
            let read = books_where(catalog, user, |b| b.read).await?;
            let series: HashSet<String> = read.into_iter().filter_map(|b| b.series_id).collect();
            for id in &series {
                state.trackers.finished(&user.id, id).await?;
            }
            answer(series.len())
        }
        C::GetOidc {} => match &state.oidc {
            Some(oidc) => answer(OidcLink {
                name: oidc.settings.name.clone(),
                linked: accounts.is_linked(&user.id).await?,
            }),
            None => done(),
        },
        C::LinkOidc {} => {
            let oidc = state.oidc.as_ref().filter(|_| !caller.session.is_empty());
            let purpose = Purpose::Link {
                user: user.id.clone(),
            };
            let started = oidc.ok_or(Error::Forbidden)?.begin(purpose)?;
            answer(crate::api::oidc::address(state, &started.id))
        }
        C::ListKeys {} => answer(accounts.keys(&user.id).await?),
        C::CreateKey { name } => {
            // A key that leaks must not be able to make itself a spare.
            if caller.session.is_empty() {
                return Err(Error::Forbidden);
            }
            answer(accounts.create_key(&user.id, &name).await?)
        }
        C::DeleteKey { key_id } => {
            accounts.delete_key(&user.id, &key_id).await?;
            state.kobo.forget(&key_id).await?;
            done()
        }
        C::ChangePassword { current, new } => {
            accounts
                .change_password(&user.id, &current, &new, caller.session)
                .await?;
            done()
        }

        // Metadata
        C::UpdateFields { payload } => update_fields(state, user, payload).await,
        C::DeleteBook { book_id } => {
            let (book, _) = catalog.stored_book(user, &book_id).await?;
            scanner.ignore(&book.path).await?;
            forget_book(state, &record_id(&book.id)).await?;
            done()
        }
        C::DeleteSeries { series_id } => {
            let series = catalog.stored_series(user, &series_id).await?;
            let id = record_id(&series.id);
            scanner.ignore(&series.path).await?;
            for book in repo.get_books_by_series(&id).await? {
                scanner.ignore(&book.path).await?;
                let id = record_id(&book.id);
                reading.delete_item(&id).await?;
                state.annotations.delete_book(&id).await?;
                state.texts.delete_book(&id).await?;
                state.reviews.delete_item(&id).await?;
            }
            repo.delete_series(&id).await?;
            reading.delete_item(&id).await?;
            state.reviews.delete_item(&id).await?;
            done()
        }
        C::CreateManualBook { fields } => {
            let mut book = BookRecord::from_form(&fields);
            book.path.clear();
            safe_image(&book.cover_url)?;
            let created = repo.create_book(book).await?;
            answer(DisplayBook::from(created))
        }
        C::CreateManualSeries { fields } => {
            let mut series = SeriesRecord::from_form(&fields);
            series.path.clear();
            safe_image(&series.cover_url)?;
            answer(repo.create_series(series).await?.into_display(0, 0))
        }
        C::InsertNewBookByProvider {
            external_id,
            provider_id,
        } => {
            let creds = state.credentials().await?;
            let book =
                metadata_service::insert_book(repo, provider(provider_id)?, &external_id, &creds)
                    .await
                    .map_err(provider_error)?;
            answer(catalog.book(user, &record_id(&book.id)).await?)
        }
        C::AddSeriesByProvider {
            name, provider_id, ..
        } => {
            let creds = state.credentials().await?;
            let kind = provider(provider_id)?;
            get_provider(kind)
                .ok_or_else(|| Error::invalid("This provider is not available"))?
                .insert_series_surreal(repo, &name, "", &creds)
                .await
                .map_err(provider_error)?;
            done()
        }
        C::RefreshMetadata { book_id } => {
            let (book, _) = catalog.stored_book(user, &book_id).await?;
            refresh(
                state,
                provider(book.provider_id)?,
                "book",
                &record_id(&book.id),
            )
            .await
        }
        C::RefreshMetadataByProvider {
            id,
            provider: provider_id,
            item_type,
        } => {
            let id = known_item(catalog, user, &item_type, &id).await?;
            refresh(state, provider(provider_id)?, &item_type, &id).await
        }
        C::FillBlankImages {} => {
            metadata_service::fill_blank_images(repo).await?;
            done()
        }
        C::MarvelSearchOnly { name, date } => {
            let creds = state.credentials().await?;
            marvel_service::get_marvel_api_search(
                &name,
                date,
                &creds.marvel_private_key,
                &creds.marvel_public_key,
            )
            .await
            .map_err(provider_error)
        }
        C::MarvelGetComics { name, date } => {
            let creds = state.credentials().await?;
            marvel_service::get_marvel_api_comics(
                &name,
                &date,
                &creds.marvel_private_key,
                &creds.marvel_public_key,
            )
            .await
            .map_err(provider_error)
        }
        C::AnilistSearchOnly { name } => {
            let found = anilist_service::api_anilist_get_search(&name)
                .await
                .map_err(provider_error)?;
            answer(found)
        }
        C::GooglebooksGetComics { name } => {
            let creds = state.credentials().await?;
            googlebooks_service::search_gbapi_comics_by_name(&name, creds.google_books_api_key)
                .await
                .map_err(provider_error)
        }
        C::OpenlibraryGetComics { name } => answer(
            openlibrary_service::get_olapi_search(&name)
                .await
                .map_err(provider_error)?,
        ),
        C::MetronSearchSeries { name } => answer(
            metron_service::search_series(&name, &metron(state).await?)
                .await
                .map_err(provider_error)?,
        ),
        C::MetronGetComics { name, year } => metron_service::search_issues_by_series_and_year(
            &name,
            year.as_deref(),
            &metron(state).await?,
        )
        .await
        .map_err(provider_error),

        // Libraries and administration
        C::GetAllScanPaths {} => answer(catalog.scan_paths(user).await?),
        C::CreateScanPath {
            name,
            path,
            local_only,
        } => {
            let path = library_folder(&path)?;
            let known = repo.get_all_scan_paths().await?;
            if known.iter().any(|k| Path::new(&k.path) == path) {
                return Err(Error::invalid("This folder is already a library"));
            }
            scanner.stop_ignoring(&path).await?;
            repo.create_scan_path(&library_name(&name)?, &path.to_string_lossy(), local_only)
                .await?;
            state.schedule.libraries_changed();
            scanner.start();
            done()
        }
        C::UpdateScanPath {
            scan_path_id,
            name,
            path,
            local_only,
        } => {
            let known = repo.get_all_scan_paths().await?;
            let current = known
                .iter()
                .find(|k| record_id(&k.id) == scan_path_id)
                .ok_or(Error::NotFound("Library"))?;
            // The screens send back the virtual path when it was not changed.
            let path = if VirtualPath::is_virtual(&path) {
                current.path.clone()
            } else {
                library_folder(&path)?.to_string_lossy().to_string()
            };
            repo.update_scan_path(&scan_path_id, &library_name(&name)?, &path, local_only)
                .await?;
            state.schedule.libraries_changed();
            scanner.start();
            done()
        }
        C::DeleteScanPath { scan_path_id } => {
            repo.delete_scan_path(&scan_path_id).await?;
            state.schedule.libraries_changed();
            done()
        }
        C::ScanAllLibraries {} => {
            scanner.start();
            answer(scanner.status())
        }
        C::ScanStatus {} => {
            let mut status = scanner.status();
            if !user.is_admin() {
                // These name folders of the server.
                status.current.clear();
                status.errors.clear();
            }
            answer(status)
        }
        C::GetScanSettings {} => answer(state.schedule.settings()),
        C::SaveScanSettings { settings } => {
            state.schedule.save(settings)?;
            done()
        }
        C::GetAnalysisSettings {} => answer(state.analysis.settings()),
        C::SaveAnalysisSettings { settings } => {
            state.analysis.save(settings, &state.pages)?;
            done()
        }
        C::AnalysisStatus {} => answer(state.analysis.status()),
        C::DownloadPanelModel {} => {
            state.analysis.download_model(&state.config.panel_model_url);
            done()
        }
        C::BrowseFolders { path } => {
            let listing = tokio::task::spawn_blocking(move || browse(path.as_deref())).await?;
            answer(listing?)
        }
        C::ListBackups {} => answer(state.backups.list()),
        C::CreateBackup {} => answer(state.backups.create().await?),
        C::RestoreBackup {
            name,
            replace,
            moved,
        } => {
            let restored = state.backups.restore(&name, replace, &moved).await;
            answer(restored.map_err(|e| Error::invalid(format!("{e:#}")))?)
        }
        C::DeleteBackup { name } => {
            let deleted = state.backups.delete(&name);
            deleted.map_err(|e| Error::invalid(e.to_string()))?;
            done()
        }
        C::FindDuplicates {} => {
            state.duplicates.start(repo.get_all_books().await?);
            done()
        }
        C::GetDuplicates {} => answer(state.duplicates.status()),
        C::RemoveDuplicates { keep, remove } => {
            let checked = state.duplicates.check(&keep, &remove);
            checked.map_err(|e| Error::invalid(e.to_string()))?;
            answer(remove_duplicates(state, &keep, remove).await?)
        }
        C::RemoveRepeatedPages { keys } => answer(remove_repeated(state, keys).await?),
        C::GetCredentialDefinitions {} => {
            // The others are for the app's downloaders and organizer.
            const USED: &[&str] = &["Marvel", "Google Books", "Metron", "Translation"];
            let mut definitions = all_credential_definitions();
            definitions.retain(|d| USED.contains(&d.provider.as_str()));
            answer(definitions)
        }
        C::GetApiCredentials {} => answer(repo.get_all_api_credentials().await?),
        C::SaveApiCredentials { credentials } => {
            let known = all_credential_definitions();
            for (key, value) in &credentials {
                if known.iter().any(|d| d.key == *key) {
                    repo.upsert_api_credential(key, value).await?;
                }
            }
            done()
        }
        C::ListUsers {} => answer(accounts.list().await?),
        C::CreateUser { user } => answer(accounts.create(user).await?),
        C::UpdateUser { user_id, user } => answer(accounts.update(&user_id, user).await?),
        C::DeleteUser { user_id } => {
            accounts.delete(&user_id).await?;
            reading.delete_user(&user_id).await?;
            state.lists.delete_owner(&user_id).await?;
            state.trackers.delete_reader(&user_id).await?;
            state.annotations.delete_reader(&user_id).await?;
            state.reviews.delete_reader(&user_id).await?;
            state.koreader.delete_user(&user_id).await?;
            done()
        }
    }
}

fn target(path: &str) -> Option<Target> {
    VirtualPath::parse(path).map(|p| p.target)
}

async fn books_where(
    catalog: &Catalog,
    user: &User,
    keep: impl Fn(&DisplayBook) -> bool,
) -> Result<Vec<DisplayBook>> {
    let mut books = catalog.books(user).await?;
    books.retain(keep);
    Ok(books)
}

async fn visible_books(catalog: &Catalog, user: &User) -> Result<HashSet<String>> {
    let (books, _) = catalog.records(user).await?;
    Ok(books.iter().map(|b| record_id(&b.id)).collect())
}

async fn visible_items(catalog: &Catalog, user: &User) -> Result<HashSet<String>> {
    let (books, series) = catalog.records(user).await?;
    let books = books.iter().map(|b| record_id(&b.id));
    Ok(books
        .chain(series.iter().map(|s| record_id(&s.id)))
        .collect())
}

async fn known_book(catalog: &Catalog, user: &User, id: &str) -> Result<String> {
    Ok(record_id(&catalog.stored_book(user, id).await?.0.id))
}

async fn known_item(catalog: &Catalog, user: &User, item_type: &str, id: &str) -> Result<String> {
    match item_type {
        "book" => known_book(catalog, user, id).await,
        "series" => Ok(record_id(&catalog.stored_series(user, id).await?.id)),
        _ => Err(Error::invalid("Invalid item_type")),
    }
}

/// When a change was made. A clock that runs ahead must not win forever.
fn moment(at: Option<&str>) -> DateTime<Utc> {
    let now = Utc::now();
    at.and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map_or(now, |t| t.with_timezone(&Utc).min(now))
}

/// The lists of a reader, without the books of others they may not open.
pub async fn lists(state: &AppState, user: &User) -> Result<Vec<BookList>> {
    let mut lists = state.lists.all(&user.id, user.is_admin()).await?;
    if lists.iter().all(|l| l.entries.is_empty()) {
        return Ok(lists);
    }
    let (books, series) = state.catalog.records(user).await?;
    let visible = visible_items(&state.catalog, user).await?;
    let shelf = Shelf::new(&books, &series);
    for list in &mut lists {
        let own = list.mine;
        list.entries.retain_mut(|entry| {
            let known = entry.item.as_ref().is_none_or(|id| visible.contains(id));
            if !known {
                entry.item = None;
            }
            known || own
        });
        shelf.complete(&mut list.entries);
    }
    Ok(lists)
}

fn status(name: &str) -> Result<Value> {
    status_fields(name).ok_or_else(|| Error::invalid("Invalid status"))
}

fn provider(id: u8) -> Result<ProviderKind> {
    ProviderKind::from_id(id).ok_or_else(|| Error::invalid("Unknown provider"))
}

async fn refresh(state: &AppState, kind: ProviderKind, item_type: &str, id: &str) -> Result<Value> {
    let creds = state.credentials().await?;
    metadata_service::refresh(&state.repo, kind, item_type, id, &creds)
        .await
        .map_err(provider_error)?;
    done()
}

async fn metron(state: &AppState) -> Result<MetronCredentials> {
    let creds = state.credentials().await?;
    Ok(MetronCredentials {
        api_key: creds.metron_api_key,
        username: creds.metron_username,
        password: creds.metron_password,
    })
}

/// Covers are links to the web. A path would let an editor publish any image of
/// the server.
fn safe_image(url: &Option<String>) -> Result<()> {
    match url.as_deref() {
        None | Some("") => Ok(()),
        Some(url) if url.starts_with("http://") || url.starts_with("https://") => Ok(()),
        Some(url) if url.starts_with("data:image/") => Ok(()),
        _ => Err(Error::invalid("Images must be web links")),
    }
}

async fn update_fields(state: &AppState, user: &User, update: FieldsUpdate) -> Result<Value> {
    let id = known_item(&state.catalog, user, &update.item_type, &update.id).await?;
    let mut mine = Map::new();
    let mut shared = HashMap::new();
    for (key, value) in update.fields {
        let is_image = matches!(key.as_str(), "cover_url" | "bg_url");
        if READER_FIELDS.contains(&key.as_str()) {
            mine.insert(key, value);
        } else if SERVER_FIELDS.contains(&key.as_str())
            || is_image && value.as_str().is_some_and(VirtualPath::is_virtual)
        {
            continue;
        } else {
            if is_image {
                safe_image(&value.as_str().map(str::to_string))?;
            }
            shared.insert(key, value);
        }
    }

    if !shared.is_empty() {
        if !allows(user, Access::Edit) {
            return Err(Error::Forbidden);
        }
        if update.item_type == "book" {
            let record = state.repo.get_book_by_id(&id).await?;
            ensure_fits::<BookRecord>(record, &shared)?;
            state.repo.update_book_fields(&id, shared).await?;
        } else {
            let record = state.repo.get_series_by_id(&id).await?;
            ensure_fits::<SeriesRecord>(record, &shared)?;
            state.repo.update_series_fields(&id, shared).await?;
        }
    }
    if let Some(unread) = mine.remove("unread") {
        if unread == json!(true) {
            mine.insert("read".into(), json!(false));
            mine.insert("reading".into(), json!(false));
        }
    }
    if !mine.is_empty() {
        state.reading.update(&user.id, &id, mine.into()).await?;
    }
    done()
}

/// Refuses values of the wrong type. Stored, they would make the item, and every
/// list that holds it, unreadable.
fn ensure_fits<T: Serialize + DeserializeOwned>(
    record: Option<T>,
    fields: &HashMap<String, Value>,
) -> Result<()> {
    let mut data = serde_json::to_value(record.ok_or(Error::NotFound("Item"))?)?;
    if let Some(map) = data.as_object_mut() {
        map.remove("id");
    }
    for (key, value) in fields {
        match key.split_once('.') {
            None => data[key] = value.clone(),
            Some(("extra", _)) => {}
            Some(_) => return Err(Error::invalid(format!("Unknown field: {key}"))),
        }
    }
    serde_json::from_value::<T>(data)
        .map(|_| ())
        .map_err(|e| Error::invalid(format!("Invalid value: {e}")))
}

fn valid_session(session: Value) -> Result<ReadingSessionRecord> {
    let mut session: ReadingSessionRecord =
        serde_json::from_value(session).map_err(|e| Error::invalid(e.to_string()))?;
    let id_ok = !session.session_id.is_empty()
        && session.session_id.len() <= 64
        && session
            .session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !id_ok {
        return Err(Error::invalid("Invalid session id"));
    }
    if parse_time(&session.started_at).is_none() || parse_time(&session.ended_at).is_none() {
        return Err(Error::invalid("Invalid session time"));
    }
    let short = |text: String| text.chars().take(300).collect::<String>();
    // To the server its own books are the local ones. An app linked to it tells
    // them apart when it merges them with others.
    session.source = "local".into();
    session.server_id = None;
    session.book_ref = short(session.book_ref);
    session.title = short(session.title);
    session.series_title = session.series_title.map(short);
    session.format = session.format.map(short);
    session.duration_secs = session.duration_secs.clamp(0, MAX_SESSION_SECS);
    session.pages_read = session.pages_read.max(0);
    session.page_count = session.page_count.max(0);
    Ok(session)
}

async fn stats_data(
    state: &AppState,
    user: &User,
) -> Result<(Vec<StatBook>, usize, Vec<ReadingSessionRecord>)> {
    let (books, series) = state.catalog.records(user).await?;
    let by_id: HashMap<String, &SeriesRecord> =
        series.iter().map(|s| (record_id(&s.id), s)).collect();
    // Virtual paths hide the size of the files, but the scan noted it.
    let sizes: HashMap<String, i64> = state
        .repo
        .get_all_books()
        .await?
        .iter()
        .filter_map(|b| {
            let size = b.extra.get(crate::catalog::FILE_SIZE)?.as_i64()?;
            Some((record_id(&b.id), size))
        })
        .collect();
    let books = books
        .iter()
        .filter(|b| !b.path.is_empty())
        .map(|b| {
            let series = b.series_id.as_ref().and_then(|id| by_id.get(id).copied());
            let mut book = StatBook::from_local(b, series);
            book.size_bytes = sizes.get(&book.book_ref).copied().unwrap_or(0);
            book.source_label = state.config.name.clone();
            book
        })
        .collect();
    let sessions = state.reading.sessions(&user.id).await?;
    Ok((books, series.len(), sessions))
}

fn library_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(Error::invalid("Give the library a name"));
    }
    Ok(name.to_string())
}

fn library_folder(path: &str) -> Result<PathBuf> {
    let path = path.trim();
    let folder = Path::new(path);
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(Error::invalid(format!(
            "'{path}' is not a folder of the server"
        )));
    }
    Ok(std::fs::canonicalize(folder)?)
}

fn browse(path: Option<&str>) -> Result<FolderListing> {
    let start = path.map(str::trim).filter(|p| !p.is_empty());
    let Some(path) = start.or(if cfg!(windows) { None } else { Some("/") }) else {
        // Windows has no folder above its drives.
        let drives = ('A'..='Z')
            .map(|letter| format!("{letter}:\\"))
            .filter(|drive| Path::new(drive).exists())
            .map(|drive| FolderEntry {
                name: drive.clone(),
                path: drive,
            })
            .collect();
        return Ok(FolderListing {
            path: String::new(),
            parent: None,
            folders: drives,
        });
    };
    let dir = library_folder(path)?;
    let mut folders: Vec<FolderEntry> = std::fs::read_dir(&dir)
        .map_err(|e| Error::invalid(format!("This folder cannot be opened: {e}")))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| FolderEntry {
            name: e.file_name().to_string_lossy().to_string(),
            path: e.path().to_string_lossy().to_string(),
        })
        .filter(|f| !f.name.starts_with('.'))
        .collect();
    folders.sort_by_key(|f| f.name.to_lowercase());
    Ok(FolderListing {
        parent: dir.parent().map(|p| p.to_string_lossy().to_string()),
        path: dir.to_string_lossy().to_string(),
        folders,
    })
}
