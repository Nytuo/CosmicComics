//! Reading pages and covers out of book files. No extraction to a working
//! folder and no UI progress here: that part belongs to the desktop app.

use crate::services::comic_archive::ComicArchive;
use crate::utils::is_image_file;
use pdfium_render::prelude::*;
use std::{fs, io, path::Path};
use tracing::{error, info};

/// Extract the first image from an archive or directory at the given path and return it
/// as raw bytes.  Supports zip/cbz/cbr/rar and plain directories of images.
pub async fn extract_first_image_from_path(
    book_path: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let path = Path::new(book_path);

    if path.is_dir() {
        return extract_first_image_bytes_from_directory(book_path);
    }

    let owned = book_path.to_string();
    tokio::task::spawn_blocking(move || {
        let path = Path::new(&owned);
        let is_epub = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("epub"));
        if is_epub {
            if let Ok(cover) = crate::services::epub_service::read_cover(path) {
                return Ok(cover);
            }
        }
        ComicArchive::open(path)?.read_page(0)
    })
    .await?
}

/// Read the first image from a directory of image files and return its bytes.
fn extract_first_image_bytes_from_directory(
    dir_path: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let fn_start = std::time::Instant::now();
    info!(
        "[dir] extract_first_image_bytes_from_directory: {}",
        dir_path
    );

    let mut image_files: Vec<std::path::PathBuf> = Vec::new();
    let t_scan = std::time::Instant::now();
    if let Ok(entries) = fs::read_dir(dir_path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && is_image_file(&p.to_string_lossy()) {
                image_files.push(p);
            }
        }
    }
    info!(
        "[dir] directory scan: {} image files found in {:.2?}",
        image_files.len(),
        t_scan.elapsed()
    );

    let t_sort = std::time::Instant::now();
    image_files.sort();
    info!("[dir] sort in {:.2?}", t_sort.elapsed());

    if let Some(first) = image_files.first() {
        info!("[dir] reading first image: {:?}", first);
        let t_read = std::time::Instant::now();
        let data = fs::read(first)?;
        info!(
            "[dir] read {} bytes in {:.2?} (total {:.2?})",
            data.len(),
            t_read.elapsed(),
            fn_start.elapsed()
        );
        Ok(data)
    } else {
        error!("[dir] no image files found in directory: {}", dir_path);
        Err("No image files found in directory".into())
    }
}

/// Detect image extension from magic bytes.
pub fn detect_image_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        "webp"
    } else if bytes.starts_with(b"GIF") {
        "gif"
    } else if bytes.starts_with(&[0x42, 0x4D]) {
        "bmp"
    } else {
        "jpg"
    }
}

/// Download an image from a URL and save it to `covers_dir` on disk.
/// `filename` is the base filename without extension (will be sanitised).
/// Returns the absolute path of the saved file.
pub async fn download_image_to_disk(
    url: &str,
    covers_dir: &str,
    filename: &str,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    if url.is_empty() {
        return Err("Empty URL".into());
    }
    info!("[cover] Downloading cover from {}", url);
    fs::create_dir_all(covers_dir)?;

    let response = reqwest::get(url).await?;
    if !response.status().is_success() {
        return Err(format!("HTTP {} fetching cover: {}", response.status(), url).into());
    }
    let bytes = response.bytes().await?;
    if bytes.is_empty() {
        return Err("Empty image response".into());
    }
    let ext = detect_image_ext(&bytes);
    let safe_name: String = filename
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let file_path = format!("{}/{}.{}", covers_dir, safe_name, ext);
    fs::write(&file_path, &*bytes)?;
    info!("[cover] Saved cover → {}", file_path);
    Ok(file_path)
}

/// Save raw image bytes to `covers_dir` on disk.
/// `filename` is the base filename without extension (will be sanitised).
/// Returns the absolute path of the saved file.
pub fn save_image_bytes_to_disk(
    bytes: &[u8],
    covers_dir: &str,
    filename: &str,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    fs::create_dir_all(covers_dir)?;
    let ext = detect_image_ext(bytes);
    let safe_name: String = filename
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let file_path = format!("{}/{}.{}", covers_dir, safe_name, ext);
    fs::write(&file_path, bytes)?;
    info!("[cover] Saved extracted cover → {}", file_path);
    Ok(file_path)
}

/// Get a specific page (0-indexed) from an archive at the given path.
/// Returns the image bytes for that page.
pub async fn get_page_from_path(
    book_path: &str,
    page_number: i64,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let path = Path::new(book_path);

    if path.is_dir() {
        info!(
            "[dir] get_page_from_path: directory mode, page={}",
            page_number
        );
        return get_page_from_directory(book_path, page_number as usize);
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();

    info!(
        "[get_page_from_path] ext={} page={} path={}",
        ext, page_number, book_path
    );
    let t = std::time::Instant::now();
    let result = match ext.as_str() {
        "pdf" => get_page_from_pdf(book_path, page_number as usize).await,
        _ => {
            let owned = book_path.to_string();
            tokio::task::spawn_blocking(move || {
                ComicArchive::open(Path::new(&owned))?.read_page(page_number as usize)
            })
            .await?
        }
    };
    info!(
        "[get_page_from_path] ext={} page={} completed in {:.2?}",
        ext,
        page_number,
        t.elapsed()
    );
    result
}

/// Get a specific page from a plain directory of image files (0-indexed, sorted).
fn get_page_from_directory(
    dir_path: &str,
    page_number: usize,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let fn_start = std::time::Instant::now();
    info!(
        "[dir] get_page_from_directory: page={} path={}",
        page_number, dir_path
    );

    let t_scan = std::time::Instant::now();
    let mut image_files: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(dir_path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && is_image_file(&p.to_string_lossy()) {
                image_files.push(p);
            }
        }
    }
    info!(
        "[dir] scan: {} image files found in {:.2?}",
        image_files.len(),
        t_scan.elapsed()
    );

    let t_sort = std::time::Instant::now();
    image_files.sort();
    info!("[dir] sort in {:.2?}", t_sort.elapsed());

    let target = image_files.get(page_number).ok_or_else(|| {
        format!(
            "Page {} out of range (total: {})",
            page_number,
            image_files.len()
        )
    })?;

    info!("[dir] reading page {} from {:?}", page_number, target);
    let t_read = std::time::Instant::now();
    let data = fs::read(target)?;
    info!(
        "[dir] read {} bytes in {:.2?} (total {:.2?})",
        data.len(),
        t_read.elapsed(),
        fn_start.elapsed()
    );
    Ok(data)
}

/// Get a specific page from a PDF rendered as a WebP image.
async fn get_page_from_pdf(
    pdf_path: &str,
    page_number: usize,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let pdf_path = pdf_path.to_string();
    tokio::task::spawn_blocking(move || {
        let pdfium = crate::services::pdfium_service::create_instance()?;
        let doc = pdfium.load_pdf_from_file(&pdf_path, None)?;

        let page = doc
            .pages()
            .get(page_number as u16)
            .map_err(|e| format!("Failed to get PDF page {}: {}", page_number, e))?;

        let image = page
            .render_with_config(
                &PdfRenderConfig::new()
                    .set_target_width(1200)
                    .render_form_data(true),
            )?
            .as_image()
            .into_rgb8();

        let mut buf = io::Cursor::new(Vec::new());
        image.write_to(&mut buf, image::ImageFormat::WebP)?;
        Ok(buf.into_inner())
    })
    .await?
}

/// Count the number of pages (images) in an archive at the given path.
pub async fn get_pages_count_from_path(
    book_path: &str,
) -> Result<i64, Box<dyn std::error::Error + Send + Sync>> {
    let path = Path::new(book_path);

    if path.is_dir() {
        info!(
            "[dir] get_pages_count_from_path: directory mode path={}",
            book_path
        );
        let t = std::time::Instant::now();
        let count = fs::read_dir(book_path)?
            .flatten()
            .filter(|e| {
                let p = e.path();
                p.is_file() && is_image_file(&p.to_string_lossy())
            })
            .count() as i64;
        info!("[dir] counted {} images in {:.2?}", count, t.elapsed());
        return Ok(count);
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();

    info!("[get_pages_count_from_path] ext={} path={}", ext, book_path);
    let t = std::time::Instant::now();
    let result = match ext.as_str() {
        "pdf" => {
            let pdf_path = book_path.to_string();
            let count = tokio::task::spawn_blocking(move || {
                let pdfium = crate::services::pdfium_service::create_instance()?;
                let doc = pdfium.load_pdf_from_file(&pdf_path, None)?;
                Ok::<i64, Box<dyn std::error::Error + Send + Sync>>(doc.pages().len() as i64)
            })
            .await??;
            Ok(count)
        }
        _ => {
            let owned = book_path.to_string();
            tokio::task::spawn_blocking(move || {
                ComicArchive::open(Path::new(&owned))?
                    .page_count()
                    .map(|count| count as i64)
            })
            .await?
        }
    };
    info!(
        "[get_pages_count_from_path] ext={} completed in {:.2?}",
        ext,
        t.elapsed()
    );
    result
}
