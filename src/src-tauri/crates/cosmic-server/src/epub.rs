//! Comics as fixed-layout EPUBs, for e-readers that open nothing else.

use crate::error::{Error, Result};
use crate::pages::{Page, Pages};
use quick_xml::escape::escape;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Wider than any e-reader, and light enough for their processors.
const WIDTH: u32 = 1600;

/// A type every e-reader knows, with the size of the image.
fn prepare(page: Page) -> (Page, u32, u32) {
    let size = |bytes: &[u8]| {
        image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok())
    };
    if !matches!(page.content_type, "image/jpeg" | "image/png") {
        if let Ok(image) = image::load_from_memory(&page.bytes) {
            let mut bytes = Vec::new();
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85);
            if image.to_rgb8().write_with_encoder(encoder).is_ok() {
                let (width, height) = (image.width(), image.height());
                let content_type = "image/jpeg";
                return (
                    Page {
                        bytes,
                        content_type,
                    },
                    width,
                    height,
                );
            }
        }
    }
    let (width, height) = size(&page.bytes).unwrap_or((1200, 1800));
    (page, width, height)
}

const STYLE: &str = "html,body{margin:0;padding:0}img{display:block;width:100%;height:100%}";

/// Writes the EPUB of a comic, and returns where it is.
pub async fn of_comic(pages: &Pages, book: &Path, id: &str, title: &str) -> Result<PathBuf> {
    let (file, _guard) = pages.converted(book).await?;
    if file.exists() {
        return Ok(file);
    }
    let count = pages.count(book).await?;
    if count == 0 {
        return Err(Error::NotFound("Page"));
    }
    let partial = file.with_extension("partial");
    let mut zip = ZipWriter::new(std::fs::File::create(&partial)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // Has to come first, and uncompressed.
    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;
    zip.start_file("META-INF/container.xml", packed)?;
    zip.write_all(
        br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    )?;
    let (mut manifest, mut spine) = (String::new(), String::new());
    for index in 0..count {
        // One bad page does not cost the whole book.
        let Ok(page) = pages.page_within(book, index, WIDTH).await else {
            continue;
        };
        let (page, width, height) = tokio::task::spawn_blocking(move || prepare(page)).await?;
        let ext = if page.content_type == "image/png" {
            "png"
        } else {
            "jpg"
        };
        zip.start_file(format!("i{index}.{ext}"), stored)?;
        zip.write_all(&page.bytes)?;
        zip.start_file(format!("p{index}.xhtml"), packed)?;
        write!(
            zip,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>{n}</title>\
             <meta name=\"viewport\" content=\"width={width}, height={height}\"/><style>{STYLE}</style></head>\
             <body><img src=\"i{index}.{ext}\" alt=\"{n}\"/></body></html>",
            n = index + 1
        )?;
        let cover = if index == 0 {
            " properties=\"cover-image\""
        } else {
            ""
        };
        manifest.push_str(&format!(
            "<item id=\"i{index}\" href=\"i{index}.{ext}\" media-type=\"{}\"{cover}/>\
             <item id=\"p{index}\" href=\"p{index}.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            page.content_type
        ));
        spine.push_str(&format!("<itemref idref=\"p{index}\"/>"));
    }
    let title = escape(title);
    zip.start_file("nav.xhtml", packed)?;
    write!(
        zip,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\">\
         <head><title>{title}</title></head><body><nav epub:type=\"toc\"><ol><li><a href=\"p0.xhtml\">{title}</a></li></ol></nav></body></html>"
    )?;
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    zip.start_file("content.opf", packed)?;
    write!(
        zip,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\" prefix=\"rendition: http://www.idpf.org/vocab/rendition/#\">\n\
         <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:identifier id=\"id\">urn:cosmic:{}</dc:identifier><dc:title>{title}</dc:title><dc:language>en</dc:language>\
         <meta property=\"dcterms:modified\">{now}</meta><meta property=\"rendition:layout\">pre-paginated</meta><meta property=\"rendition:spread\">none</meta><meta name=\"cover\" content=\"i0\"/></metadata>\n\
         <manifest><item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n{manifest}</manifest>\n<spine>{spine}</spine>\n</package>",
        escape(id)
    )?;
    zip.finish()?;
    std::fs::rename(partial, &file)?;
    Ok(file)
}
