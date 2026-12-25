//! The operations a server offers.
//!
//! Names and arguments are the ones of the app's own Tauri commands: a screen
//! written for the local library works on a server's without knowing which one
//! it talks to.

use crate::account::{NewUser, UserUpdate};
use crate::annotation::Annotation;
use crate::backup::MovedFolder;
use crate::list::ListDraft;
use crate::review::Review;
use crate::text::PageText;
use crate::tracker::{TrackerMatch, TrackerService};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Who may run a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    /// Any signed-in user. Only touches what belongs to them.
    Read,
    /// Users allowed to change books and series, and administrators.
    Edit,
    /// Administrators.
    Admin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusByTitle {
    pub set_to: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldsUpdate {
    pub item_type: String,
    pub id: String,
    pub fields: HashMap<String, Value>,
}

macro_rules! library_commands {
    ($( $access:ident $wire:literal $variant:ident { $( $field:ident : $ty:ty ),* } )*) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(tag = "command", content = "args", rename_all_fields = "camelCase")]
        pub enum LibraryCommand {
            $( #[serde(rename = $wire)] $variant { $( $field: $ty ),* }, )*
        }

        impl LibraryCommand {
            /// Every command name a server understands.
            pub const NAMES: &'static [&'static str] = &[ $( $wire ),* ];

            pub fn name(&self) -> &'static str {
                match self { $( Self::$variant { .. } => $wire, )* }
            }

            pub fn access(&self) -> Access {
                match self { $( Self::$variant { .. } => Access::$access, )* }
            }
        }
    };
}

library_commands! {
    // Browsing
    Read "get_all_books" GetAllBooks {}
    Read "get_book_by_id" GetBookById { book_id: String }
    Read "search_books" SearchBooks { query: String }
    Read "get_books_by_series" GetBooksBySeries { series_id: String }
    Read "get_books_by_path" GetBooksByPath { path: String }
    Read "get_all_series" GetAllSeries {}
    Read "get_series_by_id" GetSeriesById { series_id: String }
    Read "get_field_schema" GetFieldSchema { provider_id: u8, item_type: String }

    // Opening a book: it looks like a folder of page images
    Read "is_directory" IsDirectory { path: String }
    Read "path_exists" PathExists { path: String }
    Read "list_images_in_directory" ListImagesInDirectory { path: String }
    Read "get_panels" GetPanels { path: String, page: usize, rtl: bool }
    Read "get_files_and_folders_list" GetFilesAndFoldersList { path: String }

    // What belongs to the reader. `at` is when a change made offline happened:
    // it loses to anything read since on another device.
    Read "update_reading_progress" UpdateReadingProgress { book_id: String, page_number: i64, page_count: Option<i64>, panel: Option<i64>, at: Option<String> }
    Read "update_book_status_one" UpdateBookStatusOne { set_to: String, book_id: String, at: Option<String> }
    Read "update_book_status_all" UpdateBookStatusAll { payload: StatusByTitle }
    Read "update_series_status" UpdateSeriesStatus { set_to: String, series_id: String }
    Read "toggle_favorite" ToggleFavorite { item_type: String, id: String }
    Read "update_rating" UpdateRating { item_type: String, id: String, rating: i64 }
    Read "get_reviews" GetReviews { item: Option<String> }
    Read "save_review" SaveReview { review: Review }
    Read "get_bookmarks" GetBookmarks { book_id: Option<String> }
    Read "create_bookmark" CreateBookmark { book_id: String, page: i64 }
    Read "delete_bookmark" DeleteBookmark { bookmark_id: String }
    Read "get_annotations" GetAnnotations { book_id: Option<String> }
    Read "save_annotation" SaveAnnotation { annotation: Annotation }
    Read "delete_annotation" DeleteAnnotation { annotation_id: String }
    Read "get_page_text" GetPageText { book_id: String, page: usize }
    Edit "save_page_text" SavePageText { book_id: String, page: usize, text: PageText }
    Read "get_text_coverage" GetTextCoverage {}
    Read "search_text" SearchText { query: String }
    Read "translate_text" TranslateText { texts: Vec<String>, to: String }
    Read "get_lists" GetLists {}
    Read "save_list" SaveList { list: ListDraft }
    Read "delete_list" DeleteList { list_id: String }
    Read "import_cbl" ImportCbl { content: String }
    Read "export_cbl" ExportCbl { list_id: String }
    Read "stats_record_session" StatsRecordSession { session: Value }
    Read "stats_get_overview" StatsGetOverview { source: Option<String>, server_id: Option<String>, offset_minutes: i32, refresh: Option<bool> }
    Read "stats_get_year" StatsGetYear { year: i32, offset_minutes: i32 }
    Read "server_stats_data" StatsData {}
    Read "stats_clear_history" StatsClearHistory {}
    Read "get_user_config" GetUserConfig {}
    Read "write_user_config" WriteUserConfig { config: Map<String, Value> }
    Read "server_list_keys" ListKeys {}
    Read "server_create_key" CreateKey { name: String }
    Read "server_delete_key" DeleteKey { key_id: String }
    Read "tracker_status" TrackerStatus {}
    Read "tracker_begin" TrackerBegin { service: TrackerService, client: String }
    Read "tracker_connect" TrackerConnect { service: TrackerService, name: String, secret: String }
    Read "tracker_disconnect" TrackerDisconnect { service: TrackerService }
    Read "tracker_links" TrackerLinks { series_id: String }
    Read "tracker_search" TrackerSearch { service: TrackerService, query: String }
    Read "tracker_link" TrackerLink { series_id: String, service: TrackerService, found: Option<TrackerMatch> }
    Read "tracker_send_everything" TrackerSendEverything {}
    Read "server_get_oidc" GetOidc {}
    Read "server_link_oidc" LinkOidc {}
    Read "server_change_password" ChangePassword { current: String, new: String }

    // Metadata. `update_fields` also carries favorites and statuses, so the
    // server checks the fields themselves.
    Read "update_fields" UpdateFields { payload: FieldsUpdate }
    Edit "delete_book" DeleteBook { book_id: String }
    Edit "delete_series" DeleteSeries { series_id: String }
    Edit "create_manual_book" CreateManualBook { fields: HashMap<String, Value> }
    Edit "create_manual_series" CreateManualSeries { fields: HashMap<String, Value> }
    Edit "insert_new_book_by_provider" InsertNewBookByProvider { external_id: String, provider_id: u8 }
    Edit "add_series_by_provider" AddSeriesByProvider { name: String, path: String, provider_id: u8 }
    Edit "refresh_metadata" RefreshMetadata { book_id: String }
    Edit "refresh_metadata_by_provider" RefreshMetadataByProvider { id: String, provider: u8, item_type: String }
    Edit "fill_blank_images" FillBlankImages {}
    Edit "marvel_search_only" MarvelSearchOnly { name: String, date: Option<String> }
    Edit "marvel_get_comics" MarvelGetComics { name: String, date: String }
    Edit "anilist_search_only" AnilistSearchOnly { name: String }
    Edit "googlebooks_get_comics" GooglebooksGetComics { name: String }
    Edit "openlibrary_get_comics" OpenlibraryGetComics { name: String }
    Edit "metron_search_series" MetronSearchSeries { name: String }
    Edit "metron_get_comics" MetronGetComics { name: String, year: Option<String> }

    // Libraries and administration
    Read "get_all_scan_paths" GetAllScanPaths {}
    Admin "create_scan_path" CreateScanPath { name: String, path: String, local_only: bool }
    Admin "update_scan_path" UpdateScanPath { scan_path_id: String, name: String, path: String, local_only: bool }
    Admin "delete_scan_path" DeleteScanPath { scan_path_id: String }
    Admin "scan_all_libraries" ScanAllLibraries {}
    Read "server_scan_status" ScanStatus {}
    Admin "server_get_scan_settings" GetScanSettings {}
    Admin "server_save_scan_settings" SaveScanSettings { settings: ScanSettings }
    Admin "server_get_analysis_settings" GetAnalysisSettings {}
    Admin "server_save_analysis_settings" SaveAnalysisSettings { settings: AnalysisSettings }
    Admin "server_analysis_status" AnalysisStatus {}
    Admin "server_download_panel_model" DownloadPanelModel {}
    Admin "server_browse_folders" BrowseFolders { path: Option<String> }
    Admin "list_backups" ListBackups {}
    Admin "create_backup" CreateBackup {}
    Admin "restore_backup" RestoreBackup { name: String, replace: bool, moved: Vec<MovedFolder> }
    Admin "delete_backup" DeleteBackup { name: String }
    Admin "find_duplicates" FindDuplicates {}
    Admin "get_duplicates" GetDuplicates {}
    Admin "remove_duplicates" RemoveDuplicates { keep: String, remove: Vec<String> }
    Admin "remove_repeated_pages" RemoveRepeatedPages { keys: Vec<String> }
    Admin "get_credential_definitions" GetCredentialDefinitions {}
    Admin "get_api_credentials" GetApiCredentials {}
    Admin "save_api_credentials" SaveApiCredentials { credentials: HashMap<String, String> }
    Admin "server_list_users" ListUsers {}
    Admin "server_create_user" CreateUser { user: NewUser }
    Admin "server_update_user" UpdateUser { user_id: String, user: UserUpdate }
    Admin "server_delete_user" DeleteUser { user_id: String }
}

/// When the server looks for new books.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanSettings {
    /// Minutes between scans. 0 turns them off.
    pub interval_minutes: u64,
    /// Scan as soon as a folder changes.
    pub watch: bool,
}

/// How the server finds panels.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PanelEngine {
    /// Follows the gutters. Fast, and needs nothing.
    #[default]
    Simple,
    /// The panel model, once downloaded. Slower.
    Ai,
}

/// What the server works out from the pages ahead of the readers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AnalysisSettings {
    /// Find the panels of every page in advance.
    pub panels: bool,
    /// Read the words of every page in advance.
    pub text: bool,
    /// Used in advance and when a reader asks.
    pub engine: PanelEngine,
    /// Language of the books, under the name of its Tesseract data.
    pub language: String,
    /// Libraries in another language, by id. Empty: their words are not read.
    pub libraries: std::collections::BTreeMap<String, String>,
}

impl Default for AnalysisSettings {
    fn default() -> Self {
        Self {
            panels: false,
            text: false,
            engine: PanelEngine::Simple,
            language: "eng".into(),
            libraries: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelModelStatus {
    pub installed: bool,
    pub downloading: bool,
    /// Of the download, out of 100.
    pub percent: u8,
    pub error: Option<String>,
}

/// Progress of the work on pages.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AnalysisStatus {
    pub running: bool,
    /// Book being looked at.
    pub current: String,
    pub page: u64,
    pub pages: u64,
    /// Books done, among `total`.
    pub done: u64,
    pub total: u64,
    pub finished_at: Option<String>,
    pub errors: Vec<String>,
    /// Languages Tesseract can read here. Empty when it is not installed.
    pub languages: Vec<String>,
    pub model: PanelModelStatus,
}

/// Progress of the library scan.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanStatus {
    pub running: bool,
    /// Folder being looked at.
    pub current: String,
    pub done: u64,
    pub total: u64,
    pub added_series: u64,
    pub added_books: u64,
    /// Books whose file is gone. They come back with it.
    pub missing_books: u64,
    pub finished_at: Option<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FolderListing {
    /// The folder listed, empty at the top.
    pub path: String,
    pub parent: Option<String>,
    pub folders: Vec<FolderEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FolderEntry {
    pub name: String,
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn commands_use_the_names_and_arguments_of_the_app() {
        let command: LibraryCommand = serde_json::from_value(json!({
            "command": "update_reading_progress",
            "args": { "bookId": "book:a", "pageNumber": 4 }
        }))
        .unwrap();
        assert!(matches!(
            &command,
            LibraryCommand::UpdateReadingProgress { book_id, page_number: 4, page_count: None, panel: None, at: None } if book_id == "book:a"
        ));
        assert_eq!(command.name(), "update_reading_progress");
        assert_eq!(command.access(), Access::Read);

        let command: LibraryCommand =
            serde_json::from_value(json!({ "command": "get_all_books", "args": {} })).unwrap();
        assert!(LibraryCommand::NAMES.contains(&command.name()));
    }

    #[test]
    fn administration_is_not_open_to_everyone() {
        for (command, args) in [
            ("server_list_users", json!({})),
            ("scan_all_libraries", json!({})),
            ("get_api_credentials", json!({})),
            ("server_browse_folders", json!({ "path": "/" })),
        ] {
            let command: LibraryCommand =
                serde_json::from_value(json!({ "command": command, "args": args })).unwrap();
            assert_eq!(command.access(), Access::Admin, "{}", command.name());
        }
    }

    #[test]
    fn every_command_is_documented() {
        let guide = include_str!("../../../../../API.md");
        for name in LibraryCommand::NAMES {
            assert!(
                guide.contains(&format!("| `{name}` |")),
                "{name} is not in API.md"
            );
        }
    }

    #[test]
    fn unknown_commands_are_refused() {
        let parsed = serde_json::from_value::<LibraryCommand>(
            json!({ "command": "read_text_file", "args": { "path": "/etc/passwd" } }),
        );
        assert!(parsed.is_err());
    }
}
