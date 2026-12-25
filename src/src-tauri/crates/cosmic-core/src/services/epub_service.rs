//! Reads what an EPUB says about itself: title, authors, series and cover.

use crate::models::common::DisplayCreator;
use crate::services::comic_archive::BoxError;
use crate::services::local_metadata_service::LocalMetadata;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Largest package document that is read. Real ones are a few hundred KB.
const MAX_XML_BYTES: u64 = 8 * 1024 * 1024;
const MAX_COVER_BYTES: u64 = 64 * 1024 * 1024;

type Epub = zip::ZipArchive<File>;

#[derive(Debug, Default)]
struct Package {
    metadata: LocalMetadata,
    cover: Option<String>,
}

pub fn read_metadata(path: &Path) -> Result<LocalMetadata, BoxError> {
    let mut epub = zip::ZipArchive::new(File::open(path)?)?;
    Ok(read_package(&mut epub)?.metadata)
}

/// The declared cover image, or an error when the book does not name one.
pub fn read_cover(path: &Path) -> Result<Vec<u8>, BoxError> {
    let mut epub = zip::ZipArchive::new(File::open(path)?)?;
    let cover = read_package(&mut epub)?
        .cover
        .ok_or("This EPUB does not declare a cover")?;
    read_entry(&mut epub, &cover, MAX_COVER_BYTES)
}

fn read_entry(epub: &mut Epub, name: &str, limit: u64) -> Result<Vec<u8>, BoxError> {
    let mut bytes = Vec::new();
    epub.by_name(name)?.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn read_package(epub: &mut Epub) -> Result<Package, BoxError> {
    let container = read_entry(epub, "META-INF/container.xml", MAX_XML_BYTES)?;
    let opf_path = find_rootfile(&String::from_utf8_lossy(&container))
        .ok_or("The EPUB has no package document")?;
    let opf = read_entry(epub, &opf_path, MAX_XML_BYTES)?;
    let base = opf_path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
    Ok(parse_package(&String::from_utf8_lossy(&opf), base))
}

fn attributes(tag: &BytesStart) -> HashMap<String, String> {
    tag.attributes()
        .flatten()
        .filter_map(|a| {
            let key = String::from_utf8_lossy(a.key.local_name().as_ref()).to_string();
            Some((key, a.unescape_value().ok()?.to_string()))
        })
        .collect()
}

fn find_rootfile(xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) | Event::Empty(tag) if tag.local_name().as_ref() == b"rootfile" => {
                return attributes(&tag).remove("full-path");
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// Resolves a manifest link against the folder of the package document.
fn resolve(base: &str, href: &str) -> String {
    let href = urlencoding::decode(href)
        .map(|h| h.into_owned())
        .unwrap_or_else(|_| href.to_string());
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    parts.join("/")
}

/// Descriptions are often HTML: keep the words.
fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_package(xml: &str, base: &str) -> Package {
    let mut reader = Reader::from_str(xml);
    let mut meta = LocalMetadata {
        format: Some("EPUB".into()),
        ..Default::default()
    };
    let mut field: Option<String> = None;
    let mut text = String::new();
    let mut in_metadata = false;
    let mut cover_id: Option<String> = None;
    let mut cover_href: Option<String> = None;
    let mut images: HashMap<String, String> = HashMap::new();

    loop {
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) => break,
        };
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(tag) | Event::Empty(tag) => {
                let name = String::from_utf8_lossy(tag.local_name().as_ref()).to_string();
                let attrs = attributes(&tag);
                let attr = |key: &str| attrs.get(key).cloned().unwrap_or_default();
                match name.as_str() {
                    "metadata" => in_metadata = true,
                    "meta" if in_metadata => match attr("name").as_str() {
                        "cover" => cover_id = attrs.get("content").cloned(),
                        "calibre:series" => meta.series_title = attrs.get("content").cloned(),
                        "calibre:series_index" => {
                            meta.issue_number = attrs
                                .get("content")
                                .map(|n| n.trim_end_matches(".0").to_string());
                        }
                        _ => {
                            let property = attr("property");
                            if !empty
                                && matches!(
                                    property.as_str(),
                                    "belongs-to-collection" | "group-position"
                                )
                            {
                                field = Some(property);
                                text.clear();
                            }
                        }
                    },
                    "item" => {
                        let href = resolve(base, &attr("href"));
                        if attr("properties").split(' ').any(|p| p == "cover-image") {
                            cover_href = Some(href.clone());
                        }
                        if attr("media-type").starts_with("image/") {
                            images.insert(attr("id"), href);
                        }
                    }
                    _ if in_metadata && !empty => {
                        field = Some(name);
                        text.clear();
                    }
                    _ => {}
                }
            }
            Event::Text(t) => {
                if field.is_some() {
                    text.push_str(&t.unescape().unwrap_or_default());
                }
            }
            Event::CData(t) => {
                if field.is_some() {
                    text.push_str(&String::from_utf8_lossy(&t));
                }
            }
            Event::End(tag) => {
                if tag.local_name().as_ref() == b"metadata" {
                    in_metadata = false;
                }
                let Some(name) = field.take() else { continue };
                let value = text.trim().to_string();
                text.clear();
                if value.is_empty() {
                    continue;
                }
                match name.as_str() {
                    "title" if meta.title.is_none() => meta.title = Some(value),
                    "creator" => meta.creators.push(DisplayCreator {
                        name: value,
                        role: Some("Author".into()),
                        image_url: None,
                    }),
                    "description" => meta.description = Some(plain_text(&value)),
                    "subject" => meta.genres.push(value),
                    "publisher" => meta.publisher = Some(value),
                    "date" if meta.year.is_none() => meta.year = Some(value),
                    "belongs-to-collection" if meta.series_title.is_none() => {
                        meta.series_title = Some(value)
                    }
                    "group-position" if meta.issue_number.is_none() => {
                        meta.issue_number = Some(value)
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }

    // EPUB 3 marks the image itself, EPUB 2 points at a manifest id. Some books
    // do neither but call the image "cover".
    let cover = cover_href
        .or_else(|| cover_id.and_then(|id| images.get(&id).cloned()))
        .or_else(|| {
            images
                .iter()
                .find(|(id, href)| {
                    id.to_lowercase().contains("cover") || href.to_lowercase().contains("cover")
                })
                .map(|(_, href)| href.clone())
        });
    Package {
        metadata: meta,
        cover,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>The Long &amp; Winding Orbit</dc:title>
    <dc:creator>Ada Writer</dc:creator>
    <dc:creator>Bo Second</dc:creator>
    <dc:description>&lt;p&gt;A &lt;b&gt;quiet&lt;/b&gt; ship.&lt;/p&gt;</dc:description>
    <dc:subject>Science Fiction</dc:subject>
    <dc:date>2019-04-01</dc:date>
    <meta name="calibre:series" content="Orbit"/>
    <meta name="calibre:series_index" content="2.0"/>
    <meta name="cover" content="img1"/>
  </metadata>
  <manifest>
    <item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml"/>
    <item id="img1" href="../images/front%20page.png" media-type="image/png"/>
  </manifest>
</package>"#;

    #[test]
    fn metadata_and_cover_come_from_the_package_document() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.epub");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#
                    .as_bytes(),
            ),
            ("OPS/book.opf", OPF.as_bytes()),
            ("images/front page.png", b"\x89PNGcover"),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();

        let meta = read_metadata(&path).unwrap();
        assert_eq!(meta.title.as_deref(), Some("The Long & Winding Orbit"));
        assert_eq!(meta.creators.len(), 2);
        assert_eq!(meta.description.as_deref(), Some("A quiet ship."));
        assert_eq!(meta.series_title.as_deref(), Some("Orbit"));
        assert_eq!(meta.issue_number.as_deref(), Some("2"));
        assert_eq!(meta.genres, vec!["Science Fiction"]);
        assert_eq!(read_cover(&path).unwrap(), b"\x89PNGcover");
    }

    #[test]
    fn epub3_series_and_cover_are_understood() {
        let package = parse_package(
            r#"<package><metadata><title>T</title>
            <meta property="belongs-to-collection" id="s">Saga</meta>
            <meta refines="s" property="group-position">3</meta></metadata>
            <manifest><item id="x" href="a.jpg" media-type="image/jpeg" properties="cover-image"/></manifest></package>"#,
            "EPUB",
        );
        assert_eq!(package.metadata.series_title.as_deref(), Some("Saga"));
        assert_eq!(package.metadata.issue_number.as_deref(), Some("3"));
        assert_eq!(package.cover.as_deref(), Some("EPUB/a.jpg"));
    }
}
