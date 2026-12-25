//! What the home screen widgets of phones show. It is left in a folder of the
//! app, where each system comes to take it: see `widget/android` and
//! `gen/apple/CosmicWidget`.

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const MOST_BOOKS: usize = 4;
const MOST_COVER: usize = 512 * 1024;

/// A book being read, as the widgets read it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetBook {
    pub id: String,
    pub title: String,
    /// "Page 12 of 80", in the language of the app.
    pub place: String,
    pub percent: u8,
    /// Where the viewer finds it.
    pub path: String,
    /// A JPEG in base64 when it comes from the app, then the name of its file.
    #[serde(default)]
    pub cover: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Widget {
    pub heading: String,
    /// What to say without books.
    pub empty: String,
    pub items: Vec<WidgetBook>,
}

fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(data.join("widget"))
}

fn write(folder: &Path, mut widget: Widget) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    widget.items.truncate(MOST_BOOKS);
    let mut covers = Vec::new();
    for book in &mut widget.items {
        let image = base64::engine::general_purpose::STANDARD
            .decode(&book.cover)
            .ok()
            .filter(|i| !i.is_empty() && i.len() <= MOST_COVER);
        book.cover = String::new();
        if let Some(image) = image {
            // Named by what it shows: a widget may be reading the former one.
            book.cover = format!("{:x}.jpg", md5::compute(&image));
            std::fs::write(folder.join(&book.cover), image)?;
            covers.push(book.cover.clone());
        }
    }
    let partial = folder.join("widget.json.tmp");
    std::fs::write(&partial, serde_json::to_vec(&widget)?)?;
    std::fs::rename(partial, folder.join("widget.json"))?;
    for file in std::fs::read_dir(folder)?.flatten() {
        let name = file.file_name().to_string_lossy().to_string();
        if name.ends_with(".jpg") && !covers.contains(&name) {
            let _ = std::fs::remove_file(file.path());
        }
    }
    Ok(())
}

/// The path of a book of the widget. A link can come from anywhere, so only
/// books that are on the widget are opened.
#[cfg(any(mobile, test))]
fn path_of(folder: &Path, link: &url::Url) -> Option<String> {
    if link.scheme() != "cosmiccomics" || link.host_str() != Some("read") {
        return None;
    }
    let id = urlencoding::decode(link.path().trim_start_matches('/')).ok()?;
    let raw = std::fs::read(folder.join("widget.json")).ok()?;
    let widget: Widget = serde_json::from_slice(&raw).ok()?;
    let book = widget.items.into_iter().find(|b| b.id == id)?;
    Some(book.path)
}

#[tauri::command]
pub fn set_widget(app: AppHandle, widget: Widget) -> Result<(), String> {
    if cfg!(mobile) {
        write(&folder(&app)?, widget).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Opens the book of a widget that was tapped.
#[cfg(mobile)]
pub fn opened(app: &AppHandle, link: &url::Url) {
    let path = folder(app).ok().and_then(|f| path_of(&f, link));
    if let Some(path) = path {
        super::open_file::open(app, Path::new(&path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_books_of_the_widget_are_opened() {
        let dir = tempfile::tempdir().unwrap();
        let book = |id: &str, cover: &str| WidgetBook {
            id: id.into(),
            title: "Saga".into(),
            place: String::new(),
            percent: 10,
            path: format!("/books/{id}.cbz"),
            cover: cover.into(),
        };
        let widget = |items| Widget {
            heading: "Continue".into(),
            empty: "Nothing".into(),
            items,
        };
        write(dir.path(), widget(vec![book("book:old", "b2xk")])).unwrap();
        write(dir.path(), widget(vec![book("book:a b", "bmV3")])).unwrap();
        let covers = std::fs::read_dir(dir.path()).unwrap().flatten();
        let covers = covers.filter(|f| f.path().extension().is_some_and(|e| e == "jpg"));
        assert_eq!(covers.count(), 1);

        let path = |link: &str| path_of(dir.path(), &link.parse().unwrap());
        let found = path("cosmiccomics://read/book%3Aa%20b");
        assert_eq!(found.as_deref(), Some("/books/book:a b.cbz"));
        assert_eq!(path("cosmiccomics://read/book%3Aold"), None);
        assert_eq!(path("https://read/book%3Aa%20b"), None);
    }
}
