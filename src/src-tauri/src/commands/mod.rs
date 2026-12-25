pub mod ai_model;
pub mod analytics;
pub mod annotations;
pub mod reviews;
pub mod api;
pub mod care;
pub mod collectionner;
pub mod common;
pub mod confero;
pub mod cosmic;
pub mod database;
pub mod jellyfin;
pub mod lists;
pub mod opds;
pub mod open_file;
pub mod pdfium;
pub mod platform;
pub mod profile;
pub mod settings;
pub mod state;
pub mod stats;
pub mod sync;
pub mod texts;
pub mod trackers;
#[cfg(desktop)]
pub mod updater;
pub mod viewer;
pub mod widget;
#[cfg(desktop)]
pub mod upscaler;
#[cfg(desktop)]
pub mod streaming;
#[cfg(desktop)]
pub mod organizer;
#[allow(unused_imports)]
pub use state::AppState;
