//! The API keys the providers can use, and where they come from.

use super::ApiCredentials;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CredentialDefinition {
    pub key: String,
    pub label: String,
    pub description: String,
    pub is_secret: bool,
    pub provider: String,
}

pub fn all_credential_definitions() -> Vec<CredentialDefinition> {
    vec![
        CredentialDefinition {
            key: "marvel_public_key".into(),
            label: "Marvel Public Key".into(),
            description: "Marvel API public key (developer.marvel.com)".into(),
            is_secret: false,
            provider: "Marvel".into(),
        },
        CredentialDefinition {
            key: "marvel_private_key".into(),
            label: "Marvel Private Key".into(),
            description: "Marvel API private key — keep this secret".into(),
            is_secret: true,
            provider: "Marvel".into(),
        },
        CredentialDefinition {
            key: "google_books_api_key".into(),
            label: "Google Books API Key".into(),
            description: "Google Books API key (console.cloud.google.com)".into(),
            is_secret: true,
            provider: "Google Books".into(),
        },
        CredentialDefinition {
            key: "comicvine_api_key".into(),
            label: "ComicVine API Key".into(),
            description: "Used by the library organizer to match comic volumes".into(),
            is_secret: true,
            provider: "ComicVine".into(),
        },
        CredentialDefinition {
            key: "metron_api_key".into(),
            label: "Metron API Token".into(),
            description: "API token generated from your metron.cloud account page — takes precedence over username/password when set".into(),
            is_secret: true,
            provider: "Metron".into(),
        },
        CredentialDefinition {
            key: "metron_username".into(),
            label: "Metron Username".into(),
            description: "Your Metron.cloud account username".into(),
            is_secret: false,
            provider: "Metron".into(),
        },
        CredentialDefinition {
            key: "metron_password".into(),
            label: "Metron Password".into(),
            description: "Your Metron.cloud account password".into(),
            is_secret: true,
            provider: "Metron".into(),
        },
        CredentialDefinition {
            key: "libretranslate_url".into(),
            label: "LibreTranslate address".into(),
            description: "Address of a LibreTranslate server, yours or another: http://localhost:5000".into(),
            is_secret: false,
            provider: "Translation".into(),
        },
        CredentialDefinition {
            key: "libretranslate_api_key".into(),
            label: "LibreTranslate key".into(),
            description: "Only if that server asks for one".into(),
            is_secret: true,
            provider: "Translation".into(),
        },
        CredentialDefinition {
            key: "deepl_api_key".into(),
            label: "DeepL key".into(),
            description: "Used when there is no LibreTranslate (deepl.com/your-account/keys)".into(),
            is_secret: true,
            provider: "Translation".into(),
        },
        CredentialDefinition {
            key: "confero_token".into(),
            label: "Connection token".into(),
            description: "In Confero, open Account, Security, Sync apps and connect an app named CosmicComics. Paste its token here. It only opens Confero's sync, never your account.".into(),
            is_secret: true,
            provider: "Confero Sync".into(),
        },
        CredentialDefinition {
            key: "confero_url".into(),
            label: "Server URL (advanced)".into(),
            description: "Leave blank to use confero.nytuo.fr. Only change this if you host Confero yourself.".into(),
            is_secret: false,
            provider: "Confero Sync".into(),
        },
    ]
}

impl ApiCredentials {
    /// Reads every credential with `get`, which receives its stored name.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let read = |key: &str| get(key).unwrap_or_default();
        Self {
            marvel_public_key: read("marvel_public_key"),
            marvel_private_key: read("marvel_private_key"),
            google_books_api_key: read("google_books_api_key"),
            open_library_api_key: read("open_library_api_key"),
            metron_api_key: read("metron_api_key"),
            metron_username: read("metron_username"),
            metron_password: read("metron_password"),
        }
    }

    /// Stored values first, then environment variables (`METRON_API_KEY`...).
    pub fn from_stored(stored: &HashMap<String, String>) -> Self {
        Self::from_lookup(|key| {
            stored
                .get(key)
                .filter(|v| !v.is_empty())
                .cloned()
                .or_else(|| std::env::var(key.to_uppercase()).ok())
        })
    }
}
