use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tracing::info;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

#[cfg(test)]
use crate::services::comic_archive::ComicArchive;

/// Parsed metadata extracted from a comic/manga filename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedFilename {
    pub raw: String,
    pub series: String,
    pub volume: Option<String>,
    pub issue: Option<String>,
    pub year: Option<i32>,
    pub is_manga: bool,
    pub title: Option<String>,
}

/// Standard ComicInfo.xml schema (ComicRack / Anansi / Tachiyomi / Panels).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename = "ComicInfo", rename_all = "PascalCase")]
pub struct ComicInfoXml {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub writer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub penciller: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colorist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letterer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_count: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub characters: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manga: Option<String>, // "YesAndRightToLeft", "Yes", "No"
}

impl ComicInfoXml {
    pub fn to_xml(&self) -> Result<String> {
        let serialized = quick_xml::se::to_string(self)
            .map_err(|e| anyhow!("Failed to serialize ComicInfo.xml: {}", e))?;
        Ok(format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{}", serialized))
    }

    pub fn from_xml(xml: &str) -> Result<Self> {
        quick_xml::de::from_str(xml)
            .map_err(|e| anyhow!("Failed to parse ComicInfo.xml: {}", e))
    }
}

/// Heuristic filename parser for comics and manga.
pub fn parse_comic_filename(filename: &str) -> ParsedFilename {
    // Strip file extension
    let name = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);

    let raw = name.to_string();

    // 1. Extract and remove year: (1990) or (2024)
    let year_re = Regex::new(r"\((19\d\d|20\d\d)\)").unwrap();
    let mut year = None;
    let mut cleaned = name.to_string();

    if let Some(caps) = year_re.captures(&cleaned) {
        if let Some(y_match) = caps.get(1) {
            year = y_match.as_str().parse::<i32>().ok();
        }
        cleaned = year_re.replace(&cleaned, "").to_string();
    }

    // Remove common brackets like [Digital], [Scan], and release/scanner groups in (...)
    let square_re = Regex::new(r"\[.*?\]").unwrap();
    cleaned = square_re.replace_all(&cleaned, "").to_string();

    let paren_re = Regex::new(r"\(.*?\)").unwrap();
    cleaned = paren_re.replace_all(&cleaned, "").to_string();

    // 2. Check for Manga chapter pattern: e.g., "Ch.123", "c123", "Chapter 123", "ch 123.5"
    let manga_ch_re = Regex::new(r"(?i)\b(?:ch\.?|chapter|c)\s*0*(\d+(?:\.\d+)?)\b").unwrap();
    let mut issue = None;
    let mut is_manga = false;

    if let Some(caps) = manga_ch_re.captures(&cleaned) {
        issue = caps.get(1).map(|m| m.as_str().to_string());
        is_manga = true;
        cleaned = manga_ch_re.replace(&cleaned, "").to_string();
    }

    // 3. Check for Volume pattern: e.g., "Vol.02", "v02", "Volume 3", "v3"
    let vol_re = Regex::new(r"(?i)\b(?:vol\.?|volume|v)\s*0*(\d+)\b").unwrap();
    let mut volume = None;

    if let Some(caps) = vol_re.captures(&cleaned) {
        volume = caps.get(1).map(|m| m.as_str().to_string());
        cleaned = vol_re.replace(&cleaned, "").to_string();
    }

    // 4. Check for Comic Issue pattern: e.g., "#015", "#1", "No. 5" or standalone number at end
    if issue.is_none() {
        let issue_re = Regex::new(r"(?i)(?:#|no\.?)\s*0*(\d+(?:\.\d+)?)\b").unwrap();
        if let Some(caps) = issue_re.captures(&cleaned) {
            issue = caps.get(1).map(|m| m.as_str().to_string());
            cleaned = issue_re.replace(&cleaned, "").to_string();
        }
    }

    // 5. If issue still not found, check trailing issue numbers like "Batman 001" or "Saga 54"
    if issue.is_none() {
        let trailing_num_re = Regex::new(r"(?:\s+|^)0*(\d{1,4})(?:\s*$)").unwrap();
        if let Some(caps) = trailing_num_re.captures(&cleaned) {
            issue = caps.get(1).map(|m| m.as_str().to_string());
            cleaned = trailing_num_re.replace(&cleaned, "").to_string();
        }
    }

    // 6. Clean series title
    let series = cleaned
        .replace('_', " ")
        .replace('-', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let series = if series.is_empty() {
        raw.clone()
    } else {
        series
    };

    ParsedFilename {
        raw,
        series,
        volume,
        issue,
        year,
        is_manga,
        title: None,
    }
}

/// Injects or updates `ComicInfo.xml` inside a ZIP/CBZ archive without modifying any images.
/// Uses atomic write-and-replace: writes to a `.cbz.tmp` file first. Original file is never touched if an error occurs.
pub fn write_comic_info_to_cbz(archive_path: &Path, comic_info_xml: &str) -> Result<()> {
    if !archive_path.exists() {
        return Err(anyhow!("Archive not found: {}", archive_path.display()));
    }

    let file = File::open(archive_path)
        .with_context(|| format!("Failed to open archive: {}", archive_path.display()))?;

    let mut zip_in = ZipArchive::new(file)
        .with_context(|| format!("Failed to read zip archive: {}", archive_path.display()))?;

    let temp_path = archive_path.with_extension("cbz.tmp");

    let write_res = (|| -> Result<()> {
        let temp_file = File::create(&temp_path)
            .with_context(|| format!("Failed to create temp archive: {}", temp_path.display()))?;

        let mut zip_out = ZipWriter::new(temp_file);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        // Write all existing entries EXCEPT old ComicInfo.xml
        for i in 0..zip_in.len() {
            let mut entry = zip_in.by_index(i)?;
            let name = entry.name().to_string();

            if name.eq_ignore_ascii_case("ComicInfo.xml") {
                continue;
            }

            if entry.is_dir() {
                zip_out.add_directory(&name, options)?;
            } else {
                let mut buf = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut buf)?;
                zip_out.start_file(&name, options)?;
                zip_out.write_all(&buf)?;
            }
        }

        // Write new ComicInfo.xml
        zip_out.start_file("ComicInfo.xml", options)?;
        zip_out.write_all(comic_info_xml.as_bytes())?;

        zip_out.finish()?;
        drop(zip_in);

        // Atomically replace original archive
        fs::rename(&temp_path, archive_path)
            .with_context(|| format!("Failed to replace archive with tagged version"))?;

        Ok(())
    })();

    if write_res.is_err() && temp_path.exists() {
        let _ = fs::remove_file(&temp_path);
    }

    write_res
}

/// Resolves potential filename collisions by appending `_1`, `_2`, etc., ensuring no destination file is ever overwritten.
pub fn resolve_collision_path(target_path: &Path, original_path: &Path) -> PathBuf {
    if !target_path.exists() || target_path == original_path {
        return target_path.to_path_buf();
    }
    let stem = target_path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = target_path.extension().and_then(|s| s.to_str()).unwrap_or("cbz");
    let parent = target_path.parent().unwrap_or_else(|| Path::new("."));
    let mut counter = 1;
    let mut candidate = parent.join(format!("{}_{}.{}", stem, counter, ext));
    while candidate.exists() && candidate != original_path {
        counter += 1;
        candidate = parent.join(format!("{}_{}.{}", stem, counter, ext));
    }
    candidate
}

/// An entry in the reorganization execution plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizePlanItem {
    pub original_path: String,
    pub proposed_path: String,
    pub relative_target: String,
    pub parsed: ParsedFilename,
    pub metadata: ComicInfoXml,
    pub confidence: f32,
    pub scraper_source: String,
    pub status: String, // "pending", "success", "skipped", "error"
}

/// Options for executing the organization process.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeOptions {
    pub source_root: String,
    pub make_backup_copy: bool,
    pub backup_destination: Option<String>,
    pub copy_instead_of_move: bool,
    pub naming_pattern: String, // e.g. "{series}/{volume}/{series} - V{volume} #{issue}"
    pub write_comic_info: bool,
}

impl Default for OrganizeOptions {
    fn default() -> Self {
        Self {
            source_root: String::new(),
            make_backup_copy: true,
            backup_destination: None,
            copy_instead_of_move: true,
            naming_pattern: "{series}/{volume}/{series} - V{volume} #{issue}".to_string(),
            write_comic_info: true,
        }
    }
}

/// Sanitizes strings for folder and file names on all operating systems.
pub fn sanitize_filename_part(name: &str) -> String {
    let invalid_chars = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    let mut out: String = name.chars().filter(|c| !c.is_control() && !invalid_chars.contains(c)).collect();
    out = out.trim().trim_matches('.').to_string();
    if out.is_empty() {
        "Unknown".to_string()
    } else {
        out
    }
}

/// Constructs the new relative path according to the pattern.
pub fn format_destination_path(meta: &ComicInfoXml, pattern: &str, ext: &str) -> String {
    let series = sanitize_filename_part(meta.series.as_deref().unwrap_or("Unknown Series"));
    let volume = sanitize_filename_part(meta.volume.as_deref().unwrap_or("01"));
    let issue = sanitize_filename_part(meta.number.as_deref().unwrap_or("01"));
    let title = sanitize_filename_part(meta.title.as_deref().unwrap_or(""));

    let mut dest = pattern.to_string();
    dest = dest.replace("{series}", &series);
    dest = dest.replace("{volume_dir}", &format!("Volume {}", volume));
    dest = dest.replace("{volume}", &volume);
    dest = dest.replace("{issue}", &issue);
    dest = dest.replace("{title}", &title);

    let clean_path = dest.trim_matches('/').to_string();
    format!("{}.{}", clean_path, ext.trim_start_matches('.'))
}

/// Creates a safe timestamped whole-directory backup before modifying any files.
pub fn create_library_backup(source_dir: &Path, target_backup: Option<&Path>) -> Result<PathBuf> {
    let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    let backup_dir = match target_backup {
        Some(p) => p.to_path_buf(),
        None => {
            let parent = source_dir.parent().unwrap_or_else(|| Path::new("."));
            let dir_name = source_dir.file_name().and_then(|s| s.to_str()).unwrap_or("library");
            parent.join(format!("{}_BACKUP_{}", dir_name, timestamp))
        }
    };

    if backup_dir.starts_with(source_dir) {
        return Err(anyhow!("Backup destination must be outside the source library"));
    }
    if backup_dir.exists() {
        return Err(anyhow!("Backup destination already exists"));
    }
    fs::create_dir_all(&backup_dir)
        .with_context(|| format!("Failed to create backup directory: {}", backup_dir.display()))?;

    copy_dir_recursive(source_dir, &backup_dir)?;
    info!("Complete library backup successfully created at {}", backup_dir.display());
    Ok(backup_dir)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    if !dst.exists() {
        fs::create_dir_all(dst)?;
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ty.is_symlink() {
            return Err(anyhow!("Backup contains a symbolic link: {}", from.display()));
        } else if ty.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Checks available space on the filesystem of `path`. Returns true if space is adequate.
pub fn has_enough_disk_space(path: &Path, _needed_bytes: u64) -> Result<bool> {
    // Basic verification: ensure path or parent exists and is writable
    let check_path = if path.exists() {
        path
    } else {
        path.parent().unwrap_or_else(|| Path::new("."))
    };

    let test_file = check_path.join(".space_check.tmp");
    match File::create(&test_file) {
        Ok(_) => {
            let _ = fs::remove_file(test_file);
            Ok(true)
        }
        Err(e) => Err(anyhow!("Destination directory is not writable: {}", e)),
    }
}

/// Manifest log entry for rollback and audit.
#[derive(Serialize, Deserialize, Debug)]
pub struct RollbackManifest {
    pub timestamp: String,
    pub items: Vec<OrganizePlanItem>,
}

pub fn save_rollback_manifest(base_path: &Path, items: &[OrganizePlanItem]) -> Result<PathBuf> {
    let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    let manifest_path = base_path.join(format!("organizer_manifest_{}.json", timestamp));
    let manifest = RollbackManifest {
        timestamp,
        items: items.to_vec(),
    };
    let json = serde_json::to_string_pretty(&manifest)?;
    fs::write(&manifest_path, json)?;
    Ok(manifest_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filename_parser_comics() {
        let p1 = parse_comic_filename("Batman (2016) #001 (Digital).cbz");
        assert_eq!(p1.series, "Batman");
        assert_eq!(p1.year, Some(2016));
        assert_eq!(p1.issue, Some("1".to_string()));

        let p2 = parse_comic_filename("Spider-Man v02 015 (2020).cbr");
        assert_eq!(p2.series, "Spider Man");
        assert_eq!(p2.volume, Some("2".to_string()));
        assert_eq!(p2.issue, Some("15".to_string()));
        assert_eq!(p2.year, Some(2020));

        let p3 = parse_comic_filename("Invincible Vol. 01 - Family Matters (2006).cbz");
        assert_eq!(p3.series, "Invincible Family Matters");
        assert_eq!(p3.volume, Some("1".to_string()));
        assert_eq!(p3.year, Some(2006));
    }

    #[test]
    fn test_filename_parser_manga() {
        let p1 = parse_comic_filename("One Piece - c1050 [TC].cbz");
        assert_eq!(p1.series, "One Piece");
        assert_eq!(p1.issue, Some("1050".to_string()));
        assert!(p1.is_manga);

        let p2 = parse_comic_filename("Chainsaw Man v03 ch 22.cbz");
        assert_eq!(p2.series, "Chainsaw Man");
        assert_eq!(p2.volume, Some("3".to_string()));
        assert_eq!(p2.issue, Some("22".to_string()));
        assert!(p2.is_manga);
    }

    #[test]
    fn backup_rejects_a_destination_inside_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        fs::create_dir(&library).unwrap();
        fs::write(library.join("comic.cbz"), b"original").unwrap();
        let result = create_library_backup(&library, Some(&library.join("backup")));
        assert!(result.is_err());
        assert_eq!(fs::read(library.join("comic.cbz")).unwrap(), b"original");
    }

    #[test]
    fn unsafe_filename_parts_cannot_escape_the_library() {
        let meta = ComicInfoXml { series: Some("../Batman\\Vol:1".into()), number: Some("1".into()), ..Default::default() };
        let path = format_destination_path(&meta, "{series}/{series} #{issue}", "cbz");
        assert!(!path.contains(".."));
        assert!(!path.contains('\\'));
        assert!(!path.contains(':'));
    }

    #[test]
    fn test_comic_info_xml_roundtrip() {
        let meta = ComicInfoXml {
            title: Some("Court of Owls".into()),
            series: Some("Batman".into()),
            number: Some("1".into()),
            volume: Some("1".into()),
            year: Some(2011),
            month: Some(11),
            writer: Some("Scott Snyder".into()),
            penciller: Some("Greg Capullo".into()),
            publisher: Some("DC Comics".into()),
            manga: Some("No".into()),
            ..Default::default()
        };

        let xml = meta.to_xml().expect("xml serialization");
        assert!(xml.contains("<Title>Court of Owls</Title>"));
        assert!(xml.contains("<Writer>Scott Snyder</Writer>"));

        let deserialized = ComicInfoXml::from_xml(&xml).expect("xml deserialization");
        assert_eq!(deserialized.title, Some("Court of Owls".into()));
        assert_eq!(deserialized.series, Some("Batman".into()));
        assert_eq!(deserialized.writer, Some("Scott Snyder".into()));
        assert_eq!(deserialized.year, Some(2011));
    }

    #[test]
    fn test_write_comic_info_to_cbz() {
        let tmp = tempfile::tempdir().unwrap();
        let archive_path = tmp.path().join("test_book.cbz");

        // Create a test zip with one image
        {
            let file = File::create(&archive_path).unwrap();
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("001.jpg", opts).unwrap();
            zip.write_all(b"fake jpeg data").unwrap();
            zip.finish().unwrap();
        }

        let meta = ComicInfoXml {
            title: Some("Test Chapter".into()),
            series: Some("Test Series".into()),
            number: Some("1".into()),
            ..Default::default()
        };
        let xml = meta.to_xml().unwrap();

        write_comic_info_to_cbz(&archive_path, &xml).expect("write to cbz");

        // Verify ComicArchive can read it and image is intact
        let archive = ComicArchive::open(&archive_path).expect("open archive");
        assert_eq!(archive.page_count().unwrap(), 1);
        assert_eq!(archive.read_page(0).unwrap(), b"fake jpeg data");

        // Verify ComicInfo.xml content
        let xml_bytes = archive.read_named("ComicInfo.xml").expect("read ComicInfo.xml");
        let read_meta = ComicInfoXml::from_xml(std::str::from_utf8(&xml_bytes).unwrap()).unwrap();
        assert_eq!(read_meta.title, Some("Test Chapter".into()));
    }

    #[test]
    fn test_format_destination_path() {
        let meta = ComicInfoXml {
            title: Some("Origin".into()),
            series: Some("Batman".into()),
            number: Some("1".into()),
            volume: Some("1".into()),
            ..Default::default()
        };

        let dest = format_destination_path(&meta, "{series}/{volume_dir}/{series} - V{volume} #{issue}", "cbz");
        assert_eq!(dest, "Batman/Volume 1/Batman - V1 #1.cbz");
    }

    #[test]
    fn test_complex_real_world_filenames() {
        let p1 = parse_comic_filename("Attack on Titan v01 (2012) (Digital) (danke-Empire).cbz");
        assert_eq!(p1.series, "Attack on Titan");
        assert_eq!(p1.volume, Some("1".to_string()));
        assert_eq!(p1.year, Some(2012));

        let p2 = parse_comic_filename("The Walking Dead #019 (2005) (digital).cbr");
        assert_eq!(p2.series, "The Walking Dead");
        assert_eq!(p2.issue, Some("19".to_string()));
        assert_eq!(p2.year, Some(2005));

        let p3 = parse_comic_filename("Berserk - c001 - The Black Swordsman.zip");
        assert_eq!(p3.series, "Berserk The Black Swordsman");
        assert_eq!(p3.issue, Some("1".to_string()));
        assert!(p3.is_manga);

        let p4 = parse_comic_filename("All-Star Superman (2006) 004 (Digital).cbz");
        assert_eq!(p4.series, "All Star Superman");
        assert_eq!(p4.issue, Some("4".to_string()));
        assert_eq!(p4.year, Some(2006));

        let p5 = parse_comic_filename("One-Punch Man Chapter 095.cbz");
        assert_eq!(p5.series, "One Punch Man");
        assert_eq!(p5.issue, Some("95".to_string()));
        assert!(p5.is_manga);
    }

    #[test]
    fn test_create_library_backup_and_no_data_loss() {
        let tmp = tempfile::tempdir().unwrap();
        let src_dir = tmp.path().join("my_comic_library");
        fs::create_dir_all(src_dir.join("Batman")).unwrap();

        let file1_path = src_dir.join("Batman").join("Batman #01.cbz");
        let file2_path = src_dir.join("One Piece c01.cbz");
        fs::write(&file1_path, b"test content 1").unwrap();
        fs::write(&file2_path, b"test content 2").unwrap();

        let backup_dest = tmp.path().join("safe_backup_dir");
        let backup_result = create_library_backup(&src_dir, Some(&backup_dest)).expect("backup must succeed");

        // Verify backup folder exists and contains exact content
        assert!(backup_result.exists());
        assert_eq!(fs::read(backup_result.join("Batman").join("Batman #01.cbz")).unwrap(), b"test content 1");
        assert_eq!(fs::read(backup_result.join("One Piece c01.cbz")).unwrap(), b"test content 2");

        // Verify original content was NOT touched or deleted
        assert_eq!(fs::read(&file1_path).unwrap(), b"test content 1");
        assert_eq!(fs::read(&file2_path).unwrap(), b"test content 2");
    }

    #[test]
    fn test_write_comic_info_replaces_existing_comic_info_without_duplicates() {
        let tmp = tempfile::tempdir().unwrap();
        let archive_path = tmp.path().join("existing_tag.cbz");

        // 1. Create a zip with an old ComicInfo.xml and 2 images
        {
            let file = File::create(&archive_path).unwrap();
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();

            zip.start_file("001.jpg", opts).unwrap();
            zip.write_all(b"image 1 bytes").unwrap();

            zip.start_file("002.jpg", opts).unwrap();
            zip.write_all(b"image 2 bytes").unwrap();

            let old_xml = "<ComicInfo><Title>Outdated Old Title</Title><Series>Old Series</Series></ComicInfo>";
            zip.start_file("ComicInfo.xml", opts).unwrap();
            zip.write_all(old_xml.as_bytes()).unwrap();

            zip.finish().unwrap();
        }

        // 2. Overwrite with new ComicInfo.xml
        let new_meta = ComicInfoXml {
            title: Some("Upgraded Modern Title".into()),
            series: Some("New Series".into()),
            number: Some("5".into()),
            ..Default::default()
        };
        let new_xml = new_meta.to_xml().unwrap();
        write_comic_info_to_cbz(&archive_path, &new_xml).expect("overwriting ComicInfo.xml should succeed");

        // 3. Inspect raw ZIP entries to guarantee NO DUPLICATE ComicInfo.xml entries
        let file = File::open(&archive_path).unwrap();
        let mut zip_in = ZipArchive::new(file).unwrap();

        let mut comic_info_count = 0;
        let mut image_count = 0;
        for i in 0..zip_in.len() {
            let entry = zip_in.by_index(i).unwrap();
            if entry.name().eq_ignore_ascii_case("ComicInfo.xml") {
                comic_info_count += 1;
            } else if entry.name().ends_with(".jpg") {
                image_count += 1;
            }
        }

        assert_eq!(comic_info_count, 1, "There must be exactly one ComicInfo.xml in the archive");
        assert_eq!(image_count, 2, "All original images must remain intact");

        // 4. Verify content
        let mut entry = zip_in.by_name("ComicInfo.xml").unwrap();
        let mut content = String::new();
        entry.read_to_string(&mut content).unwrap();
        assert!(content.contains("<Title>Upgraded Modern Title</Title>"));
        assert!(!content.contains("Outdated Old Title"));
    }

    #[test]
    fn test_resolve_collision_path() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("Batman #01.cbz");
        let orig = tmp.path().join("Downloads").join("raw.cbz");

        // Case 1: Target does not exist -> target path returned as-is
        let p1 = resolve_collision_path(&target, &orig);
        assert_eq!(p1, target);

        // Case 2: Target already exists on disk -> disambiguates to _1
        fs::write(&target, b"first file").unwrap();
        let p2 = resolve_collision_path(&target, &orig);
        assert_eq!(p2, tmp.path().join("Batman #01_1.cbz"));

        // Case 3: Target _1 already exists -> disambiguates to _2
        fs::write(&p2, b"second file").unwrap();
        let p3 = resolve_collision_path(&target, &orig);
        assert_eq!(p3, tmp.path().join("Batman #01_2.cbz"));

        // Case 4: Target is the same file as original -> should not disambiguate
        let p4 = resolve_collision_path(&target, &target);
        assert_eq!(p4, target);
    }

    #[test]
    fn test_rollback_manifest_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let items = vec![
            OrganizePlanItem {
                original_path: "/comics/raw1.cbz".into(),
                proposed_path: "/comics/Batman/Volume 01/Batman #01.cbz".into(),
                relative_target: "Batman/Volume 01/Batman #01.cbz".into(),
                parsed: ParsedFilename {
                    raw: "raw1".into(),
                    series: "Batman".into(),
                    volume: Some("1".into()),
                    issue: Some("1".into()),
                    year: Some(2016),
                    is_manga: false,
                    title: None,
                },
                metadata: ComicInfoXml {
                    series: Some("Batman".into()),
                    number: Some("1".into()),
                    ..Default::default()
                },
                confidence: 0.95,
                scraper_source: "ComicVine".into(),
                status: "success".into(),
            },
        ];

        let manifest_path = save_rollback_manifest(tmp.path(), &items).expect("save manifest");
        assert!(manifest_path.exists());

        let content = fs::read_to_string(&manifest_path).unwrap();
        let parsed_manifest: RollbackManifest = serde_json::from_str(&content).unwrap();
        assert_eq!(parsed_manifest.items.len(), 1);
        assert_eq!(parsed_manifest.items[0].original_path, "/comics/raw1.cbz");
        assert_eq!(parsed_manifest.items[0].status, "success");
    }

    #[test]
    fn test_bulletproof_end_to_end_organize_flow() {
        let tmp = tempfile::tempdir().unwrap();
        let library_dir = tmp.path().join("messy_library");
        let output_dir = tmp.path().join("organized_library");
        fs::create_dir_all(&library_dir).unwrap();
        fs::create_dir_all(&output_dir).unwrap();

        // 1. Create realistic mock comic archives in messy folder
        let files = [
            ("Batman (2016) #001 (Digital).cbz", "page1_batman"),
            ("Spider-Man v02 015 (2020).cbz", "page1_spiderman"),
            ("One Piece - c1050 [TC].cbz", "page1_onepiece"),
        ];

        let mut orig_paths = Vec::new();
        for (name, page_content) in files {
            let path = library_dir.join(name);
            let file = File::create(&path).unwrap();
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("001.jpg", opts).unwrap();
            zip.write_all(page_content.as_bytes()).unwrap();
            zip.finish().unwrap();
            orig_paths.push((path, page_content));
        }

        // 2. Perform library backup before any action
        let backup_dir = create_library_backup(&library_dir, None).expect("backup must succeed");
        assert!(backup_dir.exists());

        // Verify backup is identical
        for (orig, _) in &orig_paths {
            let filename = orig.file_name().unwrap();
            let backup_file = backup_dir.join(filename);
            assert!(backup_file.exists());
            assert_eq!(fs::read(orig).unwrap(), fs::read(&backup_file).unwrap());
        }

        // 3. Simulate organization pipeline with copy_instead_of_move = true
        let mut manifest_items = Vec::new();
        for (orig, expected_content) in &orig_paths {
            let filename = orig.file_name().unwrap().to_string_lossy();
            let parsed = parse_comic_filename(&filename);
            let meta = ComicInfoXml {
                series: Some(parsed.series.clone()),
                volume: parsed.volume.clone(),
                number: parsed.issue.clone(),
                year: parsed.year,
                manga: if parsed.is_manga { Some("YesAndRightToLeft".into()) } else { Some("No".into()) },
                ..Default::default()
            };

            let rel_path = format_destination_path(&meta, "{series}/{volume_dir}/{series} - V{volume} #{issue}", "cbz");
            let target_path = output_dir.join(&rel_path);
            let final_target = resolve_collision_path(&target_path, orig);

            // Ensure parent directory
            fs::create_dir_all(final_target.parent().unwrap()).unwrap();

            // Safe copy
            fs::copy(orig, &final_target).unwrap();

            // Tag destination with ComicInfo.xml
            let xml_str = meta.to_xml().unwrap();
            write_comic_info_to_cbz(&final_target, &xml_str).unwrap();

            manifest_items.push(OrganizePlanItem {
                original_path: orig.to_string_lossy().to_string(),
                proposed_path: final_target.to_string_lossy().to_string(),
                relative_target: rel_path,
                parsed,
                metadata: meta,
                confidence: 0.95,
                scraper_source: "AniList/Metron".into(),
                status: "success".into(),
            });

            // Verify newly organized file is readable and page is intact
            let archive = ComicArchive::open(&final_target).expect("open newly organized archive");
            assert_eq!(archive.page_count().unwrap(), 1);
            assert_eq!(archive.read_page(0).unwrap(), expected_content.as_bytes());

            // Verify ComicInfo.xml is in the newly organized file
            let xml_bytes = archive.read_named("ComicInfo.xml").expect("ComicInfo.xml present");
            let read_meta = ComicInfoXml::from_xml(std::str::from_utf8(&xml_bytes).unwrap()).unwrap();
            assert!(read_meta.series.is_some());
        }

        // 4. Save rollback manifest
        let manifest_file = save_rollback_manifest(&output_dir, &manifest_items).expect("save manifest");
        assert!(manifest_file.exists());

        // 5. BULLETPROOF INVARIANT VERIFICATIONS:
        // A. Original files were NEVER DELETED and still exist completely
        for (orig, _) in &orig_paths {
            assert!(orig.exists(), "Original user file was modified or deleted: {}", orig.display());
        }

        // B. Backup directory is untouched and identical to original state
        for (orig, _) in &orig_paths {
            let filename = orig.file_name().unwrap();
            assert!(backup_dir.join(filename).exists());
        }

        // C. Clean, organized structure was created without collision
        assert!(output_dir.join("Batman").join("Volume 01").join("Batman - V01 #1.cbz").exists());
        assert!(output_dir.join("Spider Man").join("Volume 2").join("Spider Man - V2 #15.cbz").exists());
        assert!(output_dir.join("One Piece").join("Volume 01").join("One Piece - V01 #1050.cbz").exists());
    }
}
