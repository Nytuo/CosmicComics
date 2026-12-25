//! Brings to this device the book a plugin points at.
//!
//! The plugin only gives addresses. Fetching and writing are done here, so that
//! nothing but pictures and books ever reaches the disk.

use super::engine::{allowed, redirects, why, AGENT};
use cosmic_core::services::comic_archive::ArchiveKind;
use futures::{StreamExt, TryStreamExt};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use url::Url;

const PARALLEL: usize = 4;
const TRIES: usize = 3;
const MAX_PAGES: usize = 3000;
const MAX_PICTURE: usize = 100 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Address {
    Plain(String),
    With {
        url: String,
        #[serde(default)]
        headers: HashMap<String, String>,
    },
}

/// What `pages` answers: pictures to put together, or a whole book.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pages {
    Images(Vec<Address>),
    File(Address),
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

/// A name every system accepts.
pub fn safe_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let name = name.trim().trim_matches('.').trim();
    if name.is_empty() {
        "book".into()
    } else {
        name.to_string()
    }
}

async fn ask(client: &Client, hosts: &[String], at: &Address) -> Result<reqwest::Response, String> {
    let none = HashMap::new();
    let (address, headers) = match at {
        Address::Plain(url) => (url, &none),
        Address::With { url, headers } => (url, headers),
    };
    let url = Url::parse(address).map_err(|_| format!("'{address}' is not an address"))?;
    if !allowed(&url, hosts) {
        let site = url.host_str().unwrap_or_default();
        return Err(format!("This plugin may not use {site}"));
    }
    let mut request = client.get(url);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let answer = request.send().await.map_err(why)?;
    answer.error_for_status().map_err(why)
}

async fn picture(
    client: &Client,
    hosts: &[String],
    at: &Address,
) -> Result<(Vec<u8>, String), String> {
    let mut failed = String::new();
    for attempt in 0..TRIES {
        tokio::time::sleep(Duration::from_millis(500 * attempt as u64)).await;
        let fetched = async {
            let mut answer = ask(client, hosts, at).await?;
            let mut bytes = Vec::new();
            while let Some(chunk) = answer.chunk().await.map_err(err)? {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > MAX_PICTURE {
                    return Err("A page is too large".into());
                }
            }
            let kind = image::guess_format(&bytes)
                .map_err(|_| "The site did not send a picture".to_string())?;
            let ext = kind.extensions_str().first().copied().unwrap_or("jpg");
            Ok::<_, String>((bytes, ext.to_string()))
        };
        match fetched.await {
            Ok(done) => return Ok(done),
            Err(e) => failed = e,
        }
    }
    Err(failed)
}

/// Puts the book in `folder` and returns its path and its number of pages.
pub async fn download(
    pages: Pages,
    hosts: &[String],
    folder: &Path,
    name: &str,
    on_progress: impl Fn(usize, usize),
) -> Result<(PathBuf, usize), String> {
    let client = Client::builder()
        .use_rustls_tls()
        .user_agent(AGENT)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .redirect(redirects(hosts))
        .build()
        .map_err(err)?;
    tokio::fs::create_dir_all(folder).await.map_err(err)?;
    let name = safe_name(name);
    let partial = folder.join(format!("{name}.partial"));
    let done = match pages {
        Pages::Images(images) => gather(&client, images, hosts, &partial, on_progress).await,
        Pages::File(file) => whole(&client, file, hosts, &partial, on_progress).await,
    };
    let (ext, count) = match done {
        Ok(done) => done,
        Err(e) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(e);
        }
    };
    let path = folder.join(format!("{name}.{ext}"));
    tokio::fs::rename(partial, &path).await.map_err(err)?;
    Ok((path, count))
}

async fn gather(
    client: &Client,
    images: Vec<Address>,
    hosts: &[String],
    partial: &Path,
    on_progress: impl Fn(usize, usize),
) -> Result<(&'static str, usize), String> {
    let total = images.len();
    if total == 0 || total > MAX_PAGES {
        return Err("The plugin found no pages".into());
    }
    let file = std::fs::File::create(partial).map_err(err)?;
    let mut zip = zip::ZipWriter::new(file);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut fetched = futures::stream::iter(images)
        .map(|at| async move { picture(client, hosts, &at).await })
        .buffered(PARALLEL);
    let mut done = 0;
    on_progress(0, total);
    // A book with a hole in it is worse than none.
    while let Some((bytes, ext)) = fetched
        .try_next()
        .await
        .map_err(|e| format!("Page {} could not be downloaded: {e}", done + 1))?
    {
        done += 1;
        zip.start_file(format!("{done:04}.{ext}"), options)
            .map_err(err)?;
        zip.write_all(&bytes).map_err(err)?;
        on_progress(done, total);
    }
    zip.finish().map_err(err)?;
    Ok(("cbz", total))
}

async fn whole(
    client: &Client,
    at: Address,
    hosts: &[String],
    partial: &Path,
    on_progress: impl Fn(usize, usize),
) -> Result<(&'static str, usize), String> {
    let mut answer = ask(client, hosts, &at).await?;
    let total = answer.content_length().unwrap_or(0) as usize;
    let mut out = tokio::fs::File::create(partial).await.map_err(err)?;
    let mut head = Vec::new();
    let (mut written, mut told) = (0, 0);
    while let Some(chunk) = answer.chunk().await.map_err(err)? {
        if head.len() < 512 {
            head.extend_from_slice(&chunk[..chunk.len().min(512)]);
        }
        out.write_all(&chunk).await.map_err(err)?;
        written += chunk.len();
        if written - told > 512 * 1024 {
            told = written;
            on_progress(written, total.max(written));
        }
    }
    out.flush().await.map_err(err)?;
    let ext = match ArchiveKind::from_header(&head) {
        _ if head.starts_with(b"%PDF") => "pdf",
        // An EPUB is a zip that says so in its first entry.
        _ if head.windows(20).any(|w| w == b"application/epub+zip") => "epub",
        Some(ArchiveKind::Zip) => "cbz",
        Some(ArchiveKind::Rar) => "cbr",
        Some(ArchiveKind::SevenZ) => "cb7",
        Some(ArchiveKind::Tar) => "cbt",
        _ => return Err("The site did not send a book".into()),
    };
    Ok((ext, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let picture = image::RgbImage::from_pixel(4, 4, image::Rgb([9, 9, 9]));
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[tokio::test]
    async fn only_complete_books_are_kept() {
        let web = MockServer::start().await;
        let serve = |at: &'static str, body: Vec<u8>| {
            Mock::given(path(at)).respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        };
        serve("/1", png()).mount(&web).await;
        serve("/2", png()).mount(&web).await;
        serve("/bad", b"MZ\x90 a program".to_vec())
            .mount(&web)
            .await;
        serve("/book", b"%PDF-1.7 ...".to_vec()).mount(&web).await;
        let hosts = ["127.0.0.1".to_string()];
        let dir = tempfile::tempdir().unwrap();
        let at = |page: &str| Address::Plain(format!("{}{page}", web.uri()));
        let get = |pages: Pages| download(pages, &hosts, dir.path(), "Saga: 1/2", |_, _| {});

        let (book, count) = get(Pages::Images(vec![at("/1"), at("/2")])).await.unwrap();
        assert_eq!(
            (book.file_name().unwrap().to_str(), count),
            (Some("Saga_ 1_2.cbz"), 2)
        );
        let read = cosmic_core::services::comic_archive::ComicArchive::open(&book).unwrap();
        assert_eq!(read.pages().unwrap(), ["0001.png", "0002.png"]);
        std::fs::remove_file(&book).unwrap();

        assert!(get(Pages::Images(vec![at("/1"), at("/bad")]))
            .await
            .is_err());
        assert!(get(Pages::File(at("/bad"))).await.is_err());
        let elsewhere = Address::Plain("https://example.com/1".into());
        assert!(get(Pages::File(elsewhere)).await.is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

        let (book, _) = get(Pages::File(at("/book"))).await.unwrap();
        assert_eq!(book.extension().unwrap(), "pdf");
    }

    #[test]
    fn answers_of_plugins_are_understood() {
        let images = r#"{ "images": ["https://a.b/1", { "url": "https://a.b/2", "headers": { "Referer": "x" } }] }"#;
        assert!(matches!(serde_json::from_str(images).unwrap(), Pages::Images(i) if i.len() == 2));
        let file = r#"{ "file": "https://a.b/book.cbz" }"#;
        assert!(matches!(
            serde_json::from_str(file).unwrap(),
            Pages::File(_)
        ));
        assert_eq!(safe_name("../..\\x"), "_.._x");
        assert_eq!(safe_name(" . "), "book");
    }
}
