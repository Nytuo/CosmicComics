//! Opening books page by page.
//!
//! ZIP archives and folders are read in place. The other archives can only be
//! read from start to end, so they are unpacked once, and PDF pages are drawn
//! once: both land in a cache that keeps the books opened last.

use crate::error::{Error, Result};
use cosmic_core::services::archive_service::get_page_from_path;
use cosmic_core::services::comic_archive::{
    extracted_page_name, natural_cmp, ArchiveKind, ComicArchive,
};
use cosmic_core::services::panel_model;
use cosmic_core::services::panel_service::{self, Panel, PanelStore};
use cosmic_core::services::pdfium_service;
use cosmic_core::utils::is_image_file;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};

/// Books kept unpacked.
const CACHED_BOOKS: usize = 20;
const COMPLETE: &str = ".complete";
/// Widths a page is offered in. A few steps, so that readers share the copies.
const WIDTHS: &[u32] = &[480, 800, 1200, 1600, 2000];
const JPEG_QUALITY: u8 = 82;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Folder,
    Zip,
    /// Has to be unpacked.
    Archive,
    Pdf,
    /// Opened as a whole by the client.
    Ebook,
}

fn kind_of(path: &Path) -> Result<Kind> {
    if path.is_dir() {
        return Ok(Kind::Folder);
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "epub" | "ebook" => Ok(Kind::Ebook),
        "pdf" => Ok(Kind::Pdf),
        _ => match ArchiveKind::detect(path) {
            Some(ArchiveKind::Zip) => Ok(Kind::Zip),
            Some(_) => Ok(Kind::Archive),
            None => Err(Error::Failed("This file is not a readable book".into())),
        },
    }
}

pub fn is_ebook(path: &Path) -> bool {
    matches!(kind_of(path), Ok(Kind::Ebook))
}

pub struct Page {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

pub struct Pages {
    cache: PathBuf,
    /// Reduced pages, one folder per book.
    reduced: PathBuf,
    panels: PanelStore,
    /// Whether to find panels with the model rather than by the gutters.
    ai_panels: AtomicBool,
    /// Books turned into another format.
    converted: PathBuf,
    /// Reducing is heavy: a few pages at a time.
    reducing: Semaphore,
    pdf: bool,
    /// One lock per book, so that several readers opening it unpack it once.
    locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    /// The PDF library does not support being used from several threads.
    drawing: AsyncMutex<()>,
}

fn unreadable(path: &Path, e: impl std::fmt::Display) -> Error {
    tracing::warn!("Cannot read {}: {e}", path.display());
    Error::Failed("This book cannot be read: its file may be damaged".into())
}

impl Pages {
    /// `root` holds the caches of the server.
    pub fn new(root: PathBuf, pdfium_dir: &Path) -> Result<Self> {
        let (cache, reduced) = (root.join("books"), root.join("reduced"));
        fs::create_dir_all(&cache)?;
        fs::create_dir_all(&reduced)?;
        let converted = root.join("converted");
        fs::create_dir_all(&converted)?;
        let pdf = match pdfium_service::init(&pdfium_dir.to_string_lossy()) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("PDF books cannot be opened: {e}");
                false
            }
        };
        Ok(Self {
            cache,
            reduced,
            panels: PanelStore::new(root.join("panels")),
            ai_panels: AtomicBool::new(false),
            converted,
            reducing: Semaphore::new(2),
            pdf,
            locks: Mutex::default(),
            drawing: AsyncMutex::default(),
        })
    }

    /// Changes when the file does, so that a replaced book is not mixed with
    /// the pages of the old one.
    pub fn version(path: &Path) -> Result<String> {
        let meta = fs::metadata(path)?;
        let modified = meta
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let mut hash = Sha256::new();
        hash.update(path.to_string_lossy().as_bytes());
        hash.update(meta.len().to_le_bytes());
        hash.update(modified.as_nanos().to_le_bytes());
        Ok(hex::encode(&hash.finalize()[..12]))
    }

    pub async fn count(&self, path: &Path) -> Result<usize> {
        let kind = kind_of(path)?;
        let _drawing = match kind {
            Kind::Ebook => return Ok(0),
            Kind::Pdf => {
                self.ensure_pdf()?;
                Some(self.drawing.lock().await)
            }
            _ => None,
        };
        let owned = path.to_path_buf();
        tokio::task::spawn_blocking(move || match kind {
            Kind::Folder => Ok(folder_pages(&owned)?.len()),
            Kind::Pdf => count_pdf(&owned).map_err(|e| unreadable(&owned, e)),
            _ => ComicArchive::open(&owned)
                .and_then(|a| a.page_count())
                .map_err(|e| unreadable(&owned, e)),
        })
        .await?
    }

    pub async fn page(&self, path: &Path, index: usize) -> Result<Page> {
        let bytes = match kind_of(path)? {
            Kind::Ebook => return Err(Error::NotFound("Page")),
            Kind::Folder => {
                let owned = path.to_path_buf();
                tokio::task::spawn_blocking(move || -> Result<_> {
                    let pages = folder_pages(&owned)?;
                    let page = pages.get(index).ok_or(Error::NotFound("Page"))?;
                    Ok(fs::read(page)?)
                })
                .await??
            }
            Kind::Zip => {
                let owned = path.to_path_buf();
                tokio::task::spawn_blocking(move || -> Result<_> {
                    let archive = ComicArchive::open(&owned).map_err(|e| unreadable(&owned, e))?;
                    archive
                        .read_page(index)
                        .map_err(|_| Error::NotFound("Page"))
                })
                .await??
            }
            Kind::Archive => {
                let dir = self.unpacked(path).await?;
                tokio::fs::read(dir.join(extracted_page_name(index)))
                    .await
                    .map_err(|_| Error::NotFound("Page"))?
            }
            Kind::Pdf => self.pdf_page(path, index).await?,
        };
        Ok(Page {
            content_type: image_type(&bytes),
            bytes,
        })
    }

    /// A page at most about `width` pixels wide, for small screens and slow
    /// connections. The original when it is not wider or cannot be reduced.
    pub async fn page_within(&self, path: &Path, index: usize, width: u32) -> Result<Page> {
        let Some(width) = WIDTHS.iter().copied().find(|w| *w >= width) else {
            return self.page(path, index).await;
        };
        let dir = self.reduced.join(Self::version(path)?);
        let file = dir.join(format!("{index:05}-{width}"));
        if let Ok(bytes) = tokio::fs::read(&file).await {
            return Ok(Page {
                content_type: image_type(&bytes),
                bytes,
            });
        }
        let _permit = self.reducing.acquire().await?;
        let page = self.page(path, index).await?;
        let root = self.reduced.clone();
        tokio::task::spawn_blocking(move || {
            let Some(bytes) = reduce(&page.bytes, width) else {
                return Ok(page);
            };
            if !dir.exists() {
                fs::create_dir_all(&dir)?;
                evict(&root, &dir);
            }
            let partial = dir.join(format!("{index:05}-{width}.{}", crate::random_hex::<4>()));
            fs::write(&partial, &bytes)?;
            fs::rename(partial, file)?;
            Ok(Page {
                content_type: "image/jpeg",
                bytes,
            })
        })
        .await?
    }

    pub fn use_panel_model(&self, yes: bool) {
        self.ai_panels.store(yes, Ordering::Relaxed);
    }

    /// Where the panels of a page are. Found once, then kept.
    pub async fn panels(&self, path: &Path, index: usize) -> Result<Vec<Panel>> {
        let model = self.ai_panels.load(Ordering::Relaxed) && panel_model::ready();
        let mut book = Self::version(path)?;
        // Each way keeps its own results, so that changing is not stuck with them.
        if model {
            book.push_str("-ai");
        }
        if let Some(known) = self.panels.get(&book, index) {
            return Ok(known);
        }
        let _permit = self.reducing.acquire().await?;
        let page = self.page(path, index).await?;
        let found = tokio::task::spawn_blocking(move || {
            if model {
                match panel_model::detect_panels(&page.bytes) {
                    Ok(found) => return found,
                    Err(e) => tracing::warn!("The panel model failed: {e}"),
                }
            }
            // Pages no one can decode are read whole.
            panel_service::detect(&page.bytes).unwrap_or_default()
        })
        .await?;
        self.panels.put(&book, index, found.clone())?;
        Ok(found)
    }

    fn ensure_pdf(&self) -> Result<()> {
        if self.pdf {
            return Ok(());
        }
        Err(Error::Failed(
            "This server cannot open PDF books: the pdfium library is not installed".into(),
        ))
    }

    fn lock_for(&self, key: &str) -> Arc<AsyncMutex<()>> {
        let mut locks = self.locks.lock().unwrap_or_else(|e| e.into_inner());
        // Nobody holds or waits for a lock that only the map knows.
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        locks.entry(key.to_string()).or_default().clone()
    }

    /// Where the converted copy of a book goes. The guard keeps two requests
    /// from writing it at once.
    pub async fn converted(
        &self,
        path: &Path,
    ) -> Result<(PathBuf, tokio::sync::OwnedMutexGuard<()>)> {
        let key = Self::version(path)?;
        let dir = self.converted.join(&key);
        let guard = self
            .lock_for(&format!("converted:{key}"))
            .lock_owned()
            .await;
        if !dir.exists() {
            fs::create_dir_all(&dir)?;
            evict(&self.converted, &dir);
        }
        Ok((dir.join("book.epub"), guard))
    }

    async fn unpacked(&self, path: &Path) -> Result<PathBuf> {
        let key = Self::version(path)?;
        let dir = self.cache.join(&key);
        let lock = self.lock_for(&key);
        let _guard = lock.lock().await;
        if dir.join(COMPLETE).exists() {
            return Ok(dir);
        }
        let (source, target, cache) = (path.to_path_buf(), dir.clone(), self.cache.clone());
        tokio::task::spawn_blocking(move || -> Result<()> {
            // Leftovers of an interrupted run.
            let _ = fs::remove_dir_all(&target);
            let unpacked = ComicArchive::open(&source)
                .and_then(|a| a.extract_pages(&target, &mut |_, _, _| {}));
            if let Err(e) = unpacked {
                let _ = fs::remove_dir_all(&target);
                return Err(unreadable(&source, e));
            }
            fs::write(target.join(COMPLETE), "")?;
            evict(&cache, &target);
            Ok(())
        })
        .await??;
        Ok(dir)
    }

    async fn pdf_page(&self, path: &Path, index: usize) -> Result<Vec<u8>> {
        let dir = self.cache.join(Self::version(path)?);
        let file = dir.join(format!("{index:05}.webp"));
        if let Ok(bytes) = tokio::fs::read(&file).await {
            return Ok(bytes);
        }
        self.ensure_pdf()?;
        let _drawing = self.drawing.lock().await;
        if let Ok(bytes) = tokio::fs::read(&file).await {
            return Ok(bytes);
        }
        let bytes = get_page_from_path(&path.to_string_lossy(), index as i64)
            .await
            .map_err(|e| unreadable(path, e))?;
        if !dir.exists() {
            tokio::fs::create_dir_all(&dir).await?;
            evict(&self.cache, &dir);
        }
        // Written aside then renamed: readers never see half a page.
        let partial = dir.join(format!("{index:05}.part"));
        tokio::fs::write(&partial, &bytes).await?;
        tokio::fs::rename(&partial, &file).await?;
        Ok(bytes)
    }
}

/// `None` when the image is small enough, moves, or would not get lighter.
fn reduce(bytes: &[u8], width: u32) -> Option<Vec<u8>> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if reader.format()? == image::ImageFormat::Gif {
        return None;
    }
    let image = reader.decode().ok()?;
    if image.width() <= width {
        return None;
    }
    let height = (image.height() as u64 * width as u64 / image.width() as u64).max(1) as u32;
    let small = image.resize_exact(width, height, image::imageops::FilterType::Lanczos3);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&small.to_rgb8())
        .ok()?;
    (out.len() < bytes.len()).then_some(out)
}

fn count_pdf(path: &Path) -> std::result::Result<usize, String> {
    let pdfium = pdfium_service::create_instance()?;
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|e| e.to_string())?;
    Ok(document.pages().len() as usize)
}

fn folder_pages(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut names: Vec<String> = fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| !name.starts_with('.') && is_image_file(name))
        .collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    Ok(names.into_iter().map(|n| dir.join(n)).collect())
}

/// Removes the books opened longest ago. `keep` was opened just now.
fn evict(cache: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(cache) else {
        return;
    };
    let mut books: Vec<_> = entries
        .flatten()
        .filter(|e| e.path() != keep)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    books.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, dir) in books.into_iter().skip(CACHED_BOOKS - 1) {
        let _ = fs::remove_dir_all(dir);
    }
}

/// The type of an image, from its content: names inside archives lie.
pub fn image_type(bytes: &[u8]) -> &'static str {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(b"\x89PNG") {
        "image/png"
    } else if starts(b"\xFF\xD8\xFF") {
        "image/jpeg"
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if starts(b"GIF8") {
        "image/gif"
    } else if starts(b"BM") {
        "image/bmp"
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        "image/tiff"
    } else if bytes
        .get(4..12)
        .is_some_and(|b| b == b"ftypavif" || b == b"ftypavis")
    {
        "image/avif"
    } else if starts(b"\0\0\x01\0") {
        "image/x-icon"
    } else {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
        if head.contains("<svg") || head.trim_start().starts_with("<?xml") {
            "image/svg+xml"
        } else {
            "application/octet-stream"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn folders_open_in_reading_order() {
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().join("book");
        fs::create_dir(&book).unwrap();
        for n in [10, 9, 1] {
            fs::write(book.join(format!("p{n}.png")), format!("\u{89}PNG{n}")).unwrap();
        }
        fs::write(book.join(".hidden.png"), "x").unwrap();
        fs::write(book.join("notes.txt"), "x").unwrap();

        let pages = Pages::new(dir.path().join("cache"), dir.path()).unwrap();
        assert_eq!(pages.count(&book).await.unwrap(), 3);
        assert!(pages.page(&book, 0).await.unwrap().bytes.ends_with(b"1"));
        assert!(pages.page(&book, 2).await.unwrap().bytes.ends_with(b"10"));
        assert!(matches!(
            pages.page(&book, 3).await,
            Err(Error::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn pages_are_reduced_to_the_next_step() {
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().join("book");
        fs::create_dir(&book).unwrap();
        // Noise, as a flat image would be lighter than any reduced copy.
        let noise = image::RgbImage::from_fn(1800, 900, |x, y| {
            image::Rgb([(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8])
        });
        noise.save(book.join("1.png")).unwrap();
        image::RgbImage::new(300, 300)
            .save(book.join("2.png"))
            .unwrap();
        let pages = Pages::new(dir.path().join("cache"), dir.path()).unwrap();
        let size = |page: &Page| {
            let image = image::load_from_memory(&page.bytes).unwrap();
            (image.width(), image.height())
        };
        for _ in 0..2 {
            let page = pages.page_within(&book, 0, 700).await.unwrap();
            assert_eq!((size(&page), page.content_type), ((800, 400), "image/jpeg"));
        }
        let page = pages.page_within(&book, 0, 5000).await.unwrap();
        assert_eq!(size(&page), (1800, 900));
        let page = pages.page_within(&book, 1, 480).await.unwrap();
        assert_eq!(size(&page), (300, 300), "never enlarged");
    }

    #[test]
    fn only_the_latest_books_stay_unpacked() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..CACHED_BOOKS + 5 {
            fs::create_dir(dir.path().join(n.to_string())).unwrap();
        }
        let keep = dir.path().join("0");
        evict(dir.path(), &keep);
        assert!(keep.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), CACHED_BOOKS);
    }

    #[test]
    fn images_are_recognized_by_content() {
        assert_eq!(image_type(b"\xFF\xD8\xFF\xE0"), "image/jpeg");
        assert_eq!(image_type(b"\0\0\0\x20ftypavif"), "image/avif");
        assert_eq!(image_type(b"<svg xmlns='x'/>"), "image/svg+xml");
        assert_eq!(image_type(b"<html>"), "application/octet-stream");
    }
}
