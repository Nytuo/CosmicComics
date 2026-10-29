pub mod anilist_service;
mod anilist_service_test;
pub mod archive_service;
pub mod collectionner_service;
pub mod comic_archive;
pub mod googlebooks_service;
pub mod jellyfin_offline;
pub mod jellyfin_service;
mod googlebooks_service_test;
pub mod local_metadata_service;
pub mod marvel_service;
mod marvel_service_test;
pub mod matching_service;
pub mod metron_service;
pub mod openlibrary_service;
pub mod panel_detection_service;
pub mod pdfium_service;
pub mod profile_service;
pub mod stats_service;
pub mod sync_service;
#[cfg(desktop)]
pub mod comicvine_service;
#[cfg(desktop)]
pub mod organizer_service;
#[cfg(desktop)]
pub mod upscaler_service;
