//! What a client and a Cosmic Comics server say to each other.
//!
//! - [`command`]: every library operation, with who may run it.
//! - [`account`]: servers, users and sessions.
//! - [`annotation`]: highlights and notes.
//! - [`list`]: collections, reading lists and saved filters.
//! - [`backup`], [`duplicate`]: looking after a library.
//! - [`review`]: what readers think of a book.
//! - [`tracker`]: services that follow what one reads.
//! - [`path`]: how a server names its books and covers without revealing where
//!   they are on its disk.
//! - [`scope`]: how an app linked to several servers tells their items apart.

pub mod account;
pub mod annotation;
pub mod backup;
pub mod command;
pub mod duplicate;
pub mod list;
pub mod path;
pub mod review;
pub mod scope;
pub mod text;
pub mod tracker;

use serde::{Deserialize, Serialize};

/// Bumped when a client and a server of different versions stop understanding
/// each other.
pub const API_VERSION: u32 = 1;
pub const API_ROOT: &str = "/api/v1";
pub const PRODUCT: &str = "cosmic-comics-server";
/// Sent by clients on every request. A web page of another site cannot add it,
/// so a request that relies on the session cookie must carry it.
pub const CLIENT_HEADER: &str = "x-cosmic-client";

/// Body of every failed request.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
}
