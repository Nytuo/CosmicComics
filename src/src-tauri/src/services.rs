// Library services live in `cosmic-core`, shared with the server. They are
// re-exported so the app keeps a single `crate::services` namespace.
pub use cosmic_core::services::{
    anilist_service, collectionner_service, comic_archive, googlebooks_service, marvel_service,
    metadata_service, metron_service, openlibrary_service, pdfium_service, scan_service, stats_service,
};

pub mod archive_service;
#[cfg(desktop)]
pub mod comicvine_service;
pub mod cosmic_offline;
pub mod cosmic_servers;
pub mod jellyfin_offline;
pub mod jellyfin_service;
pub mod jellyfin_stats;
#[cfg(desktop)]
pub mod organizer_service;
pub mod opds_service;
pub mod panel_detection_service;
pub mod profile_service;
pub mod remote_service;
pub mod sync_service;
#[cfg(desktop)]
pub mod upscaler_service;
