//! Cosmic Comics server: one library, shared by several readers.
//!
//! Layers, from the outside in:
//! - [`api`]: HTTP. Finds out who is asking and turns answers into responses.
//! - [`commands`]: what each library command does, once it is allowed.
//! - [`catalog`], [`scanner`], [`pages`]: the library as readers see it, how it
//!   is filled, and how books are opened.
//! - [`schedule`]: when it is filled.
//! - [`analysis`]: panels and words, found ahead of the readers.
//! - [`opds`], [`koreader`], [`kobo`]: the same library for other apps and
//!   e-readers. [`epub`] turns comics into what the latter can open.
//! - [`accounts`], [`reading`]: who the readers are and what belongs to each.
//!
//! Books, series and providers come from `cosmic-core`, shared with the app.

pub mod accounts;
pub mod analysis;
pub mod api;
pub mod catalog;
pub mod commands;
pub mod config;
pub mod epub;
pub mod error;
pub mod kobo;
pub mod koreader;
pub mod oidc;
pub mod opds;
pub mod pages;
pub mod reading;
pub mod scanner;
pub mod schedule;
pub mod state;
pub mod track;

/// Random identifier or secret, as hexadecimal.
pub(crate) fn random_hex<const N: usize>() -> String {
    hex::encode(rand::random::<[u8; N]>())
}
