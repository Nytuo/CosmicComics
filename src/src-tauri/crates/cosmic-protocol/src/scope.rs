//! Telling servers apart.
//!
//! A server names its items `book:abc` and its paths `/@cosmic/self/...`. An app
//! shows several servers next to its own library, so it marks what it receives
//! (`book:abc@<server>`, `/@cosmic/<server>/...`) and removes the mark before
//! sending it back. Nothing in between has to know.

use crate::path::SELF;
use serde_json::Value;

const ID_KEYS: &[&str] = &[
    "id",
    "item",
    "listId",
    "annotationId",
    "seriesId",
    "bookId",
    "bookmarkId",
    "scanPathId",
    "series_id",
    "book_id",
    "book_ref",
];
const TABLES: &[&str] = &[
    "book:",
    "series:",
    "bookmark:",
    "scan_path:",
    "list:",
    "annotation:",
];
const PATH_PREFIX: &str = "/@cosmic/";

/// Marks every id and path in a server's answer with the server's id.
pub fn mark(value: &mut Value, server: &str) {
    rewrite(value, None, &|key, text| {
        if let Some(rest) = text.strip_prefix(&format!("{PATH_PREFIX}{SELF}/")) {
            return Some(format!("{PATH_PREFIX}{server}/{rest}"));
        }
        let is_id = key.is_some_and(|k| ID_KEYS.contains(&k))
            && TABLES.iter().any(|t| text.starts_with(t))
            && !text.contains('@');
        is_id.then(|| format!("{text}@{server}"))
    });
}

/// Removes the marks of `server` from what is about to be sent to it.
pub fn unmark(value: &mut Value, server: &str) {
    let suffix = format!("@{server}");
    let prefix = format!("{PATH_PREFIX}{server}/");
    rewrite(value, None, &|key, text| {
        if let Some(rest) = text.strip_prefix(&prefix) {
            return Some(format!("{PATH_PREFIX}{SELF}/{rest}"));
        }
        key.filter(|k| ID_KEYS.contains(k))?;
        text.strip_suffix(&suffix).map(str::to_string)
    });
}

fn rewrite(
    value: &mut Value,
    key: Option<&str>,
    change: &dyn Fn(Option<&str>, &str) -> Option<String>,
) {
    match value {
        Value::String(text) => {
            if let Some(changed) = change(key, text) {
                *text = changed;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rewrite(v, key, change)),
        Value::Object(map) => map
            .iter_mut()
            .for_each(|(k, v)| rewrite(v, Some(k.as_str()), change)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_are_marked_and_requests_unmarked() {
        let original = json!([{
            "id": "book:a1",
            "series_id": "series:s1",
            "title": "book: a memoir",
            "path": "/@cosmic/self/library/l/book/a1/x.cbz",
            "cover_url": "https://example.com/c.jpg",
            "reading_progress": { "last_page": 3 }
        }]);
        let mut value = original.clone();
        mark(&mut value, "f00d");
        assert_eq!(value[0]["id"], "book:a1@f00d");
        assert_eq!(value[0]["series_id"], "series:s1@f00d");
        assert_eq!(value[0]["title"], "book: a memoir");
        assert_eq!(value[0]["path"], "/@cosmic/f00d/library/l/book/a1/x.cbz");
        assert_eq!(value[0]["cover_url"], "https://example.com/c.jpg");

        mark(&mut value, "f00d");
        assert_eq!(
            value[0]["id"], "book:a1@f00d",
            "marking twice changes nothing"
        );

        unmark(&mut value, "f00d");
        assert_eq!(value, original);
    }

    #[test]
    fn marks_of_another_server_are_left_alone() {
        let mut args = json!({ "bookId": "book:a1@beef" });
        unmark(&mut args, "f00d");
        assert_eq!(args["bookId"], "book:a1@beef");
    }
}
