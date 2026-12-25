use anyhow::{bail, Context, Result};
use cosmic_protocol::command::ScanSettings;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

/// Settings, all read from the environment so that they fit a container.
#[derive(Debug, Clone)]
pub struct Config {
    pub address: SocketAddr,
    pub name: String,
    pub data_dir: PathBuf,
    /// Built browser client. Without it, the server still serves the app.
    pub web_dir: PathBuf,
    /// Folder holding libpdfium. Without it, PDFs cannot be opened.
    pub pdfium_dir: PathBuf,
    /// The program that reads the words of pages.
    pub tesseract: PathBuf,
    /// Where the panel model is downloaded from.
    pub panel_model_url: String,
    /// Until the administrator chooses otherwise in the app.
    pub scan: ScanSettings,
    /// Read the visitor's address from `X-Forwarded-For`. Only safe behind a
    /// proxy that sets it.
    pub trust_proxy: bool,
    /// Address readers use, for the devices that need whole links. Guessed from
    /// each request when missing.
    pub public_url: Option<String>,
    pub oidc: Option<crate::oidc::Settings>,
    pub admin: Option<(String, String)>,
    pub libraries: Vec<LibrarySeed>,
}

/// A library created at the first start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySeed {
    pub name: String,
    pub path: String,
}

pub const DEFAULT_PORT: u16 = 5577;

impl Config {
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let get = |key: &str| get(key).filter(|v| !v.trim().is_empty());
        let host: IpAddr = get("COSMIC_HOST")
            .unwrap_or_else(|| "0.0.0.0".into())
            .parse()
            .context("COSMIC_HOST must be an IP address")?;
        let port = match get("COSMIC_PORT") {
            Some(port) => port.parse().context("COSMIC_PORT must be a port number")?,
            None => DEFAULT_PORT,
        };
        let data_dir = PathBuf::from(get("COSMIC_DATA_DIR").unwrap_or_else(|| "data".into()));
        let minutes: u64 = match get("COSMIC_SCAN_INTERVAL") {
            Some(m) => m
                .parse()
                .context("COSMIC_SCAN_INTERVAL must be a number of minutes")?,
            None => 60,
        };
        let admin = match (get("COSMIC_ADMIN_USER"), get("COSMIC_ADMIN_PASSWORD")) {
            (Some(user), Some(password)) => Some((user, password)),
            (None, None) => None,
            _ => bail!("Set both COSMIC_ADMIN_USER and COSMIC_ADMIN_PASSWORD, or neither"),
        };
        Ok(Self {
            address: SocketAddr::new(host, port),
            name: get("COSMIC_NAME").unwrap_or_else(|| "Cosmic Comics".into()),
            pdfium_dir: get("COSMIC_PDFIUM_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| data_dir.clone()),
            data_dir,
            tesseract: PathBuf::from(get("COSMIC_TESSERACT").unwrap_or_else(|| "tesseract".into())),
            panel_model_url: get("COSMIC_PANEL_MODEL_URL")
                .unwrap_or_else(|| cosmic_core::services::panel_model::MODEL_URL.into()),
            web_dir: PathBuf::from(get("COSMIC_WEB_DIR").unwrap_or_else(|| "web".into())),
            scan: ScanSettings {
                interval_minutes: minutes,
                watch: get("COSMIC_WATCH").is_none_or(|v| is_yes(&v)),
            },
            trust_proxy: get("COSMIC_TRUST_PROXY").is_some_and(|v| is_yes(&v)),
            public_url: get("COSMIC_PUBLIC_URL")
                .map(|u| u.trim().trim_end_matches('/').to_string()),
            oidc: crate::oidc::Settings::from_lookup(&get)?,
            admin,
            libraries: parse_libraries(&get("COSMIC_LIBRARIES").unwrap_or_default())?,
        })
    }
}

pub(crate) fn is_yes(value: &str) -> bool {
    matches!(value.to_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

/// `Comics=/libraries/comics;Manga=/libraries/manga`
fn parse_libraries(value: &str) -> Result<Vec<LibrarySeed>> {
    value
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (name, path) = entry
                .split_once('=')
                .with_context(|| format!("COSMIC_LIBRARIES: '{entry}' is not 'Name=/path'"))?;
            Ok(LibrarySeed {
                name: name.trim().into(),
                path: path.trim().into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(vars: &[(&str, &str)]) -> Result<Config> {
        Config::from_lookup(|key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
        })
    }

    #[test]
    fn defaults_are_usable() {
        let config = config(&[]).unwrap();
        assert_eq!(config.address.port(), DEFAULT_PORT);
        assert_eq!(config.scan.interval_minutes, 60);
        assert!(config.scan.watch);
        assert!(!config.trust_proxy && config.admin.is_none());
    }

    #[test]
    fn libraries_and_mistakes_are_understood() {
        let ok = config(&[
            ("COSMIC_LIBRARIES", "Comics=/c; Manga = /m ;"),
            ("COSMIC_SCAN_INTERVAL", "0"),
            ("COSMIC_WATCH", "false"),
        ])
        .unwrap();
        assert_eq!(ok.libraries.len(), 2);
        assert_eq!(ok.libraries[1].path, "/m");
        assert_eq!(ok.scan.interval_minutes, 0);
        assert!(!ok.scan.watch);
        assert!(config(&[("COSMIC_LIBRARIES", "/c")]).is_err());
        assert!(config(&[("COSMIC_ADMIN_USER", "me")]).is_err());
    }
}
