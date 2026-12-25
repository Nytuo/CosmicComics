// Page and cover reading is shared with the server.
pub use cosmic_core::services::archive_service::*;

use crate::services::comic_archive::ComicArchive;
use futures::executor;
#[cfg(desktop)]
use headless_chrome::{Browser, LaunchOptionsBuilder};
use pdfium_render::prelude::*;
#[cfg(desktop)]
use serde_json::Value;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::Arc,
};
use tokio::sync::Mutex;
use tracing::{error, info};
#[cfg(desktop)]
use std::time::Duration;
#[cfg(desktop)]
use zip::ZipArchive;

pub async fn unzip_and_process(
    zip_path: &str,
    extract_dir: &str,
    ext: &str,

    progress_status: &Arc<Mutex<crate::commands::state::AppGlobalVariables>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let total_start = std::time::Instant::now();
    info!("[unzip_and_process] START ext={} path={}", ext, zip_path);

    let t = std::time::Instant::now();
    if Path::new(&extract_dir).exists() {
        info!("[unzip_and_process] Removing existing extract_dir ...");
        fs::remove_dir_all(&extract_dir)?;
        info!(
            "[unzip_and_process] Removed existing extract_dir in {:.2?}",
            t.elapsed()
        );
    }
    fs::create_dir_all(&extract_dir)?;

    let path_file = Path::new(&extract_dir).join("path.txt");
    let mut file = File::create(path_file)?;
    writeln!(file, "{}", zip_path)?;

    match ext {
        "pdf" => {
            info!("[unzip_and_process] Processing PDF: {}", zip_path);
            let t = std::time::Instant::now();
            convert_pdf_to_images(zip_path, extract_dir, progress_status).await?;
            info!(
                "[unzip_and_process] PDF conversion finished in {:.2?}",
                t.elapsed()
            );
        }

        #[cfg(desktop)]
        "epub" | "ebook" => {
            info!("[unzip_and_process] Processing EPUB: {}", zip_path);
            let t = std::time::Instant::now();
            extract_pdf_from_epub(zip_path, extract_dir, progress_status).await?;
            info!(
                "[unzip_and_process] EPUB extraction finished in {:.2?}",
                t.elapsed()
            );
        }

        _ => {
            info!(
                "[unzip_and_process] Processing comic archive: {}",
                zip_path
            );
            let t = std::time::Instant::now();
            extract_comic_pages(zip_path, extract_dir, progress_status).await?;
            info!(
                "[unzip_and_process] comic extraction finished in {:.2?}",
                t.elapsed()
            );
        }
    }

    info!(
        "[unzip_and_process] DONE total elapsed={:.2?}",
        total_start.elapsed()
    );
    Ok(())
}
pub async fn extract_comic_pages(
    archive_path: &str,
    extract_dir: &str,
    progress_status: &Arc<Mutex<crate::commands::state::AppGlobalVariables>>,
) -> Result<usize, Box<dyn std::error::Error + Send + Sync>> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(usize, usize, String)>();
    let path = archive_path.to_string();
    let dest = extract_dir.to_string();
    let worker = tokio::task::spawn_blocking(move || -> Result<usize, String> {
        let archive = ComicArchive::open(Path::new(&path)).map_err(|e| e.to_string())?;
        archive
            .extract_pages(Path::new(&dest), &mut |done, total, name| {
                let _ = tx.send((done, total, name.to_string()));
            })
            .map_err(|e| e.to_string())
    });

    while let Some((done, total, name)) = rx.recv().await {
        progress_status
            .lock()
            .await
            .set_progress_status(
                "unzip".to_string(),
                "loading".to_string(),
                ((done * 100) / total.max(1)).to_string(),
                name,
            )
            .await;
    }
    let count = worker.await??;

    progress_status
        .lock()
        .await
        .set_progress_status(
            "unzip".to_string(),
            "done".to_string(),
            "100".to_string(),
            "All images extracted.".to_string(),
        )
        .await;
    if count == 0 {
        info!("[comic] No images found in {}", archive_path);
    } else {
        info!("[comic] Extracted {} pages from {}", count, archive_path);
    }
    Ok(count)
}

#[cfg(desktop)]
pub async fn extract_pdf_from_epub(
    epub_path: &str,
    extract_dir: &str,

    progress_status: &Arc<Mutex<crate::commands::state::AppGlobalVariables>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let file = File::open(epub_path)?;
    let mut archive = ZipArchive::new(file)?;
    fs::create_dir_all(extract_dir)?;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let outpath = Path::new(extract_dir).join(file.name());

        if file.name().ends_with('/') {
            fs::create_dir_all(&outpath)?;
        } else {
            if let Some(p) = outpath.parent() {
                fs::create_dir_all(p)?;
            }
            let mut outfile = File::create(&outpath)?;
            std::io::copy(&mut file, &mut outfile)?;
        }
    }

    let browser = Browser::new(
        LaunchOptionsBuilder::default()
            .headless(true)
            .sandbox(false)
            .build()
            .unwrap(),
    )?;
    let total_files = fs::read_dir(extract_dir)?
        .filter(|entry| {
            if let Ok(entry) = entry {
                if let Some(ext) = entry.path().extension() {
                    return ext == "xhtml";
                }
            }
            false
        })
        .count();
    let entries = fs::read_dir(extract_dir)?;
    let mut count = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map_or(false, |e| e == "xhtml") {
            let url = format!("file://{}", path.display());
            let tab = browser.new_tab()?;
            tab.navigate_to(&url)?;
            tab.wait_until_navigated()?;
            tokio::time::sleep(Duration::from_millis(300)).await;

            let pdf_data = tab.print_to_pdf(Default::default())?;
            let output_path = format!("{}/page_{}.pdf", extract_dir, count);
            fs::write(output_path, pdf_data)?;
            count += 1;
            progress_status
                .lock()
                .await
                .set_progress_status(
                    "unzip".to_string(),
                    "Converting".to_string(),
                    ((count * 100) / total_files as u32).to_string(),
                    path.display().to_string(),
                )
                .await;
        }
    }
    progress_status
        .lock()
        .await
        .set_progress_status(
            "unzip".to_string(),
            "Merging".to_string(),
            ((count * 100) / total_files as u32).to_string(),
            "Merging PDF files".to_string(),
        )
        .await;
    let output_pdf_path = format!("{}/output.pdf", extract_dir);

    if let Err(e) = merge_pdfs(
        (0..count)
            .map(|i| format!("{}/page_{}.pdf", extract_dir, i))
            .collect::<Vec<String>>()
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<&str>>(),
        &output_pdf_path,
    ) {
        error!("Failed to merge PDFs: {}", e);
    }

    let entries = fs::read_dir(extract_dir)?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map_or(false, |e| e == "pdf") && !path.ends_with("output.pdf") {
            fs::remove_file(path)?;
        }
    }

    if let Err(e) = convert_pdf_to_images(&output_pdf_path, extract_dir, progress_status).await {
        error!("Failed to convert PDF to images: {}", e);
    }

    fs::remove_file(output_pdf_path)?;
    Ok(())
}

pub async fn convert_pdf_to_images(
    pdf_path: &str,
    output_dir: &str,

    progress_status: &Arc<Mutex<crate::commands::state::AppGlobalVariables>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let pdf_path = pdf_path.to_string();
    let output_dir = output_dir.to_string();
    let progress_status = Arc::clone(progress_status);

    tokio::task::spawn_blocking(move || {
        let pdfium = crate::services::pdfium_service::create_instance()?;
        let pdf_path = Path::new(&pdf_path);
        if !pdf_path.exists() {
            return Err(format!("PDF file does not exist: {}", pdf_path.display()).into());
        }
        let doc = pdfium.load_pdf_from_file(pdf_path, None)?;

        fs::create_dir_all(&output_dir)?;
        let total_pages = doc.pages().len();

        for (i, page) in doc.pages().iter().enumerate() {
            let image = page
                .render_with_config(
                    &PdfRenderConfig::new()
                        .set_target_width(1200)
                        .render_form_data(true),
                )?
                .as_image()
                .into_rgb8();

            let file_path = format!("{}/page_{}.webp", output_dir, i);
            image.save_with_format(file_path, image::ImageFormat::WebP)?;

            let progress_guard = executor::block_on(progress_status.lock());
            executor::block_on(progress_guard.set_progress_status(
                "unzip".to_string(),
                "loading".to_string(),
                ((i * 100) / total_pages as usize).to_string(),
                format!("page_{}", i),
            ));
        }

        let progress_guard = executor::block_on(progress_status.lock());
        executor::block_on(progress_guard.set_progress_status(
            "unzip".to_string(),
            "done".to_string(),
            "100".to_string(),
            "All pages rendered.".to_string(),
        ));

        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await?
}

#[cfg(desktop)]
fn merge_pdfs(
    input_paths: Vec<&str>,
    output_path: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let pdfium = crate::services::pdfium_service::create_instance()
        .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { e.into() })?;
    let mut merged_doc = pdfium.create_new_pdf()?;

    for input_path in input_paths {
        let source_doc = pdfium.load_pdf_from_file(input_path, None)?;
        merged_doc.pages_mut().append(&source_doc)?;
    }

    let save_path = Path::new(output_path);
    merged_doc.save_to_file(save_path)?;

    info!("Merged PDF saved to: {}", output_path);
    Ok(())
}

#[cfg(desktop)]
pub async fn scrape_images_from_webpage(
    url: &str,
    output_dir: &str,
    progress_status: &Arc<Mutex<crate::commands::state::AppGlobalVariables>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let browser = Browser::new(
        LaunchOptionsBuilder::default()
            .headless(true)
            .sandbox(false)
            .build()
            .unwrap(),
    )?;
    let tab = browser.new_tab()?;
    tab.navigate_to(url)?;
    tab.wait_until_navigated()?;

    tokio::time::sleep(Duration::from_secs(3)).await;

    info!("Scrolling page to load lazy images...");
    for _ in 0..5 {
        tab.evaluate("window.scrollBy(0, window.innerHeight);", false)?;
        tokio::time::sleep(Duration::from_millis(800)).await;
    }

    tab.evaluate("window.scrollTo(0, 0);", false)?;
    tokio::time::sleep(Duration::from_secs(1)).await;

    tab.evaluate("window.scrollTo(0, document.body.scrollHeight);", false)?;
    tokio::time::sleep(Duration::from_secs(2)).await;

    let js_code = r#"
        (function() {
            const images = [];
            const seen = new Set();
            const imgElements = document.querySelectorAll('img');
            
            imgElements.forEach(img => {
                // Check multiple possible attributes where image URLs might be stored
                const possibleSources = [
                    img.src,
                    img.getAttribute('data-src'),
                    img.getAttribute('data-lazy-src'),
                    img.getAttribute('data-original'),
                    img.getAttribute('data-srcset'),
                    img.dataset.src,
                    img.dataset.lazySrc,
                    img.dataset.original
                ];
                
                for (const src of possibleSources) {
                    if (src && src.trim() !== '' && !src.startsWith('data:')) {
                        // Handle srcset format (take first URL)
                        const url = src.split(',')[0].split(' ')[0].trim();
                        if (url && !seen.has(url)) {
                            seen.add(url);
                            images.push(url);
                        }
                    }
                }
            });
            
            return JSON.stringify(images);
        })()
    "#;

    let result = tab.evaluate(js_code, false)?;
    let mut images: Vec<String> = Vec::new();

    if let Some(Value::String(json_str)) = result.value {
        images = serde_json::from_str(&json_str)?;
    }

    info!("Found {} images on page {}", images.len(), url);
    fs::create_dir_all(output_dir)?;

    let total_images = images.len();
    let mut downloaded = 0;

    progress_status
        .lock()
        .await
        .set_progress_status(
            "download".to_string(),
            "loading".to_string(),
            "0".to_string(),
            format!("Found {} images", total_images),
        )
        .await;

    for (i, img_url) in images.iter().enumerate() {
        match reqwest::get(img_url).await {
            Ok(response) => {
                if response.status().is_success() {
                    match response.bytes().await {
                        Ok(bytes) => {
                            let file_path = format!("{}/{:05}.jpg", output_dir, i);
                            match File::create(&file_path) {
                                Ok(mut file) => {
                                    if let Err(e) = file.write_all(&bytes) {
                                        error!("Failed to write image {}: {}", i, e);
                                    } else {
                                        downloaded += 1;
                                        info!(
                                            "Downloaded image {}/{}: {}",
                                            downloaded,
                                            images.len(),
                                            img_url
                                        );

                                        let progress = ((downloaded * 100) / total_images) as u32;
                                        progress_status
                                            .lock()
                                            .await
                                            .set_progress_status(
                                                "download".to_string(),
                                                "loading".to_string(),
                                                progress.to_string(),
                                                format!(
                                                    "Downloaded {}/{}",
                                                    downloaded, total_images
                                                ),
                                            )
                                            .await;
                                    }
                                }
                                Err(e) => error!("Failed to create file for image {}: {}", i, e),
                            }
                        }
                        Err(e) => error!("Failed to get bytes for image {}: {}", img_url, e),
                    }
                } else {
                    error!("HTTP {} for image: {}", response.status(), img_url);
                }
            }
            Err(e) => error!("Failed to download image {}: {}", img_url, e),
        }
    }

    info!(
        "Successfully scraped {}/{} images from {}",
        downloaded,
        images.len(),
        url
    );

    progress_status
        .lock()
        .await
        .set_progress_status(
            "download".to_string(),
            "done".to_string(),
            "100".to_string(),
            format!("Downloaded {}/{} images", downloaded, total_images),
        )
        .await;

    tab.close(true)?;
    Ok(())
}

