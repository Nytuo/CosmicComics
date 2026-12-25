//! Finds books the library has twice, and pages that come back in many books,
//! such as advertisements and the notes of those who scanned them.

use crate::models::BookRecord;
use crate::services::comic_archive::{is_page_entry, natural_cmp, ArchiveKind};
use anyhow::{bail, Context, Result};
use base64::Engine;
use cosmic_protocol::duplicate::{
    DuplicateBook, DuplicateGroup, Duplicates, PagePlace, RepeatedPage,
};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// A page in two books may be chance, or two versions of a book.
const MIN_BOOKS: usize = 3;
const MAX_PAGES: usize = 60;
const PREVIEW: u32 = 320;
/// What was thrown away can be taken back for a month.
const KEPT: Duration = Duration::from_secs(30 * 24 * 3600);

/// Where files go instead of being erased.
pub type Discard = dyn Fn(&Path) -> Result<()> + Send + Sync;

/// A trash of our own, for the systems that have none.
pub fn trash_folder(folder: PathBuf) -> Box<Discard> {
    Box::new(move |file| {
        fs::create_dir_all(&folder)?;
        for old in fs::read_dir(&folder)?.flatten() {
            let since = old.metadata().and_then(|m| m.modified()).ok();
            let age = since.and_then(|t| SystemTime::now().duration_since(t).ok());
            if age.is_some_and(|age| age > KEPT) {
                let _ = fs::remove_file(old.path());
            }
        }
        let name = file.file_name().context("This is not a file")?;
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S%3f");
        let target = folder.join(format!("{stamp} {}", name.to_string_lossy()));
        if fs::rename(file, &target).is_err() {
            // Another disk: the original goes only once the copy is whole.
            fs::copy(file, &target)?;
            fs::remove_file(file)?;
        }
        // Counted from now, whatever the age of the file.
        if let Ok(kept) = File::options().write(true).open(&target) {
            let _ = kept.set_modified(SystemTime::now());
        }
        Ok(())
    })
}

/// A page of a CBZ, recognised without unpacking it: the archive already holds
/// a checksum of each picture.
struct ZipPage {
    entry: usize,
    key: String,
}

fn zip_pages(archive: &mut zip::ZipArchive<File>) -> Result<Vec<ZipPage>> {
    let mut pages = Vec::new();
    for entry in 0..archive.len() {
        let file = archive.by_index_raw(entry)?;
        let name = file.name().replace('\\', "/");
        if file.is_file() && is_page_entry(&name) {
            let key = format!("{:08x}-{}", file.crc32(), file.size());
            pages.push((name, ZipPage { entry, key }));
        }
    }
    pages.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    Ok(pages.into_iter().map(|(_, page)| page).collect())
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<File>> {
    Ok(zip::ZipArchive::new(File::open(path)?)?)
}

fn digest(path: &Path) -> Result<md5::Digest> {
    let mut file = File::open(path)?;
    let mut context = md5::Context::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(context.finalize()),
            n => context.consume(&buffer[..n]),
        }
    }
}

fn preview(path: &Path, key: &str) -> Result<String> {
    let mut archive = open_zip(path)?;
    let pages = zip_pages(&mut archive)?;
    let page = pages.iter().find(|p| p.key == key).context("No page")?;
    let mut bytes = Vec::new();
    archive.by_index(page.entry)?.read_to_end(&mut bytes)?;
    let small = image::load_from_memory(&bytes)?.thumbnail(PREVIEW, PREVIEW);
    let mut jpeg = Cursor::new(Vec::new());
    small
        .to_rgb8()
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)?;
    let jpeg = base64::engine::general_purpose::STANDARD.encode(jpeg.into_inner());
    Ok(format!("data:image/jpeg;base64,{jpeg}"))
}

fn id_of(book: &BookRecord) -> String {
    book.id
        .as_ref()
        .map(|id| id.to_string())
        .unwrap_or_default()
}

/// Reads the files of all books. `on_step` hears how many are done.
fn search(
    books: &[BookRecord],
    on_step: &dyn Fn(usize),
) -> (Vec<DuplicateGroup>, Vec<RepeatedPage>) {
    let files: Vec<(&BookRecord, DuplicateBook)> = books
        .iter()
        .filter_map(|book| {
            let meta = fs::metadata(&book.path).ok().filter(|m| m.is_file())?;
            let entry = DuplicateBook {
                id: id_of(book),
                file: book.path.clone(),
                size: meta.len(),
            };
            Some((book, entry))
        })
        .collect();

    // Files of the same size are compared in full, the others cannot be equal.
    let mut by_size: HashMap<u64, Vec<&DuplicateBook>> = HashMap::new();
    for (_, file) in &files {
        by_size.entry(file.size).or_default().push(file);
    }
    let mut groups = Vec::new();
    let mut copies: HashSet<&str> = HashSet::new();
    for same in by_size.into_values().filter(|same| same.len() > 1) {
        let mut by_digest: HashMap<[u8; 16], Vec<&DuplicateBook>> = HashMap::new();
        for file in same {
            if let Ok(digest) = digest(Path::new(&file.file)) {
                by_digest.entry(digest.0).or_default().push(file);
            }
        }
        for same in by_digest.into_values().filter(|same| same.len() > 1) {
            copies.extend(same[1..].iter().map(|b| b.id.as_str()));
            groups.push(DuplicateGroup {
                identical: true,
                books: same.into_iter().cloned().collect(),
            });
        }
    }

    let mut by_issue: HashMap<(&str, String), Vec<&DuplicateBook>> = HashMap::new();
    for (book, file) in files
        .iter()
        .filter(|(_, f)| !copies.contains(f.id.as_str()))
    {
        let number = book.issue_number.as_deref().unwrap_or_default().trim();
        let number = number.trim_start_matches('#').trim_start_matches('0');
        if let Some(series) = book.series_id.as_deref().filter(|_| !number.is_empty()) {
            let key = (series, number.to_lowercase());
            by_issue.entry(key).or_default().push(file);
        }
    }
    for same in by_issue.into_values().filter(|same| same.len() > 1) {
        groups.push(DuplicateGroup {
            identical: false,
            books: same.into_iter().cloned().collect(),
        });
    }
    groups.sort_by(|a, b| {
        (!a.identical, natural_key(&a.books[0].file))
            .cmp(&(!b.identical, natural_key(&b.books[0].file)))
    });

    let mut places: HashMap<String, Vec<(PagePlace, &str)>> = HashMap::new();
    for (step, (_, file)) in files.iter().enumerate() {
        on_step(step);
        let path = Path::new(&file.file);
        if copies.contains(file.id.as_str()) || ArchiveKind::detect(path) != Some(ArchiveKind::Zip)
        {
            continue;
        }
        let Ok(pages) = open_zip(path).and_then(|mut zip| zip_pages(&mut zip)) else {
            continue;
        };
        for (page, found) in pages.into_iter().enumerate() {
            let place = PagePlace {
                id: file.id.clone(),
                page,
            };
            places
                .entry(found.key)
                .or_default()
                .push((place, &file.file));
        }
    }
    let mut repeated: Vec<_> = places
        .into_iter()
        .filter(|(_, places)| {
            let books: HashSet<&str> = places.iter().map(|(p, _)| p.id.as_str()).collect();
            books.len() >= MIN_BOOKS
        })
        .collect();
    repeated.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    let pages = repeated
        .into_iter()
        .take(MAX_PAGES)
        .filter_map(|(key, places)| {
            // Without a picture to judge, nothing should be removed.
            let preview = preview(Path::new(places[0].1), &key).ok()?;
            Some(RepeatedPage {
                key,
                preview,
                places: places.into_iter().map(|(place, _)| place).collect(),
            })
        })
        .collect();
    (groups, pages)
}

fn natural_key(path: &str) -> String {
    path.to_lowercase()
}

/// Rewrites a CBZ without the pages of `keys`, and throws the original away.
/// Answers with the pages removed, and how many are left.
pub fn remove_pages(
    path: &Path,
    keys: &HashSet<String>,
    discard: &Discard,
) -> Result<(Vec<usize>, usize)> {
    let mut archive = open_zip(path)?;
    let pages = zip_pages(&mut archive)?;
    let removed: Vec<usize> = (0..pages.len())
        .filter(|&page| keys.contains(&pages[page].key))
        .collect();
    let left = pages.len() - removed.len();
    if removed.is_empty() {
        return Ok((removed, left));
    }
    if left == 0 {
        bail!("Every page of this book would go");
    }
    let gone: HashSet<usize> = removed.iter().map(|&page| pages[page].entry).collect();
    let name = path.file_name().context("This is not a file")?;
    // In the same folder, to take the place of the original in one move.
    // Hidden, so that no scan takes it for a new book.
    let draft = path.with_file_name(format!(".{}.tmp", name.to_string_lossy()));
    let written = (|| {
        let mut out = zip::ZipWriter::new(File::create(&draft)?);
        for entry in (0..archive.len()).filter(|entry| !gone.contains(entry)) {
            out.raw_copy_file(archive.by_index_raw(entry)?)?;
        }
        out.finish()?.sync_all()?;
        // Read it again before giving up the original.
        if zip_pages(&mut open_zip(&draft)?)?.len() != left {
            bail!("The new file is not right");
        }
        drop(archive);
        discard(path)?;
        fs::rename(&draft, path)?;
        Ok(())
    })();
    if let Err(e) = written {
        // When the original is already gone, the draft is the only copy.
        if path.exists() {
            let _ = fs::remove_file(&draft);
        }
        return Err(e);
    }
    Ok((removed, left))
}

/// Where a page is once those of `removed`, in order, are gone.
pub fn page_after(page: i64, removed: &[usize]) -> i64 {
    page - removed.iter().filter(|&&gone| (gone as i64) < page).count() as i64
}

/// A search at a time, whose result stays until the next one.
#[derive(Clone, Default)]
pub struct DuplicateFinder {
    state: Arc<Mutex<Duplicates>>,
}

impl DuplicateFinder {
    pub fn status(&self) -> Duplicates {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Duplicates> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts looking, unless a search is under way.
    pub fn start(&self, books: Vec<BookRecord>) {
        {
            let mut state = self.lock();
            if state.running {
                return;
            }
            *state = Duplicates {
                running: true,
                total: books.len(),
                ..Default::default()
            };
        }
        let finder = self.clone();
        tokio::task::spawn_blocking(move || {
            // Even a search that breaks must let another one start.
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                search(&books, &|done| finder.lock().done = done)
            }));
            let mut state = finder.lock();
            state.running = false;
            if let Ok((groups, pages)) = found {
                state.done = state.total;
                state.searched_at = Some(chrono::Utc::now().to_rfc3339());
                state.groups = groups;
                state.pages = pages;
            }
        });
    }

    /// Makes sure that what is about to go was found twice, and that the copy
    /// to keep is still there.
    pub fn check(&self, keep: &str, remove: &[String]) -> Result<()> {
        let state = self.lock();
        let group = state.groups.iter().find(|g| {
            let has = |id: &str| g.books.iter().any(|b| b.id == id);
            has(keep) && remove.iter().all(|id| has(id) && id != keep)
        });
        let kept = group.and_then(|g| g.books.iter().find(|b| b.id == keep));
        let kept = kept.context("These books are not duplicates of each other")?;
        if !Path::new(&kept.file).is_file() {
            bail!("The book to keep is no longer there");
        }
        Ok(())
    }

    pub fn forget_book(&self, id: &str) {
        let mut state = self.lock();
        for group in &mut state.groups {
            group.books.retain(|b| b.id != id);
        }
        state.groups.retain(|g| g.books.len() > 1);
        for page in &mut state.pages {
            page.places.retain(|p| p.id != id);
        }
        state.pages.retain(|p| !p.places.is_empty());
    }

    /// The books that have any of these pages.
    pub fn books_with(&self, keys: &HashSet<String>) -> Vec<String> {
        let state = self.lock();
        let mut ids: Vec<String> = state
            .pages
            .iter()
            .filter(|p| keys.contains(&p.key))
            .flat_map(|p| p.places.iter().map(|place| place.id.clone()))
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn pages_removed(&self, id: &str, keys: &HashSet<String>, removed: &[usize]) {
        let mut state = self.lock();
        for page in &mut state.pages {
            if keys.contains(&page.key) {
                page.places.retain(|p| p.id != id);
            }
            for place in page.places.iter_mut().filter(|p| p.id == id) {
                place.page = page_after(place.page as i64, removed) as usize;
            }
        }
        state.pages.retain(|p| !p.places.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use surrealdb::RecordId;

    fn png(shade: u8) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 4, image::Rgb([shade; 3]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn book(dir: &Path, name: &str, shades: &[u8], number: &str) -> BookRecord {
        let path = dir.join(format!("{name}.cbz"));
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("ComicInfo.xml", options).unwrap();
        zip.write_all(b"<ComicInfo/>").unwrap();
        for (index, shade) in shades.iter().enumerate() {
            zip.start_file(format!("{index}.png"), options).unwrap();
            zip.write_all(&png(*shade)).unwrap();
        }
        zip.finish().unwrap();
        BookRecord {
            id: Some(RecordId::from_table_key("book", name)),
            path: path.to_string_lossy().into(),
            issue_number: Some(number.into()),
            series_id: Some("series:s".into()),
            ..Default::default()
        }
    }

    #[test]
    fn copies_and_repeated_pages_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let books = [
            book(dir.path(), "a", &[1, 200], "1"),
            book(dir.path(), "acopy", &[1, 200], "1"),
            book(dir.path(), "b", &[2, 3, 200], "2"),
            book(dir.path(), "bother", &[2, 4], "02"),
            book(dir.path(), "c", &[5, 200, 6], "3"),
        ];
        let (groups, pages) = search(&books, &|_| {});
        let shown: Vec<_> = groups
            .iter()
            .map(|g| (g.identical, g.books.len()))
            .collect();
        assert_eq!(shown, [(true, 2), (false, 2)]);
        // The copy does not count: a, b and c have the page.
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].places.len(), 3);
        assert!(pages[0].preview.starts_with("data:image/jpeg"));
    }

    #[test]
    fn pages_leave_a_book_and_the_original_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("trash");
        let book = book(dir.path(), "c", &[5, 200, 6], "3");
        let path = Path::new(&book.path);
        let pages = zip_pages(&mut open_zip(path).unwrap()).unwrap();
        let keys = HashSet::from([pages[1].key.clone()]);
        let discard = trash_folder(trash.clone());
        let (removed, left) = remove_pages(path, &keys, &*discard).unwrap();
        assert_eq!((removed.as_slice(), left), ([1].as_slice(), 2));
        assert_eq!(zip_pages(&mut open_zip(path).unwrap()).unwrap().len(), 2);
        // What is not a page stays.
        assert!(open_zip(path).unwrap().by_name("ComicInfo.xml").is_ok());
        assert_eq!(fs::read_dir(&trash).unwrap().count(), 1);
        assert_eq!(page_after(2, &removed), 1);
        assert_eq!(page_after(1, &removed), 1);

        let all = zip_pages(&mut open_zip(path).unwrap()).unwrap();
        let all = all.into_iter().map(|p| p.key).collect();
        assert!(remove_pages(path, &all, &*discard).is_err());
        assert!(path.is_file());
    }
}
