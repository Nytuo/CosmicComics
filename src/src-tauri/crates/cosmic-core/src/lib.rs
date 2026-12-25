//! The Cosmic Comics library engine.
//!
//! One implementation of the library, used by two programs: the app (desktop
//! and mobile, through Tauri commands) and `cosmic-server` (over HTTP).

pub mod models;
pub mod preferences;
pub mod providers;
pub mod repositories;
pub mod services;
pub mod utils;
