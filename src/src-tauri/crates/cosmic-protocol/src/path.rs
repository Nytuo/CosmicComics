//! Virtual paths.
//!
//! The screens identify books by path. A server never sends the real ones: it
//! sends `/@cosmic/<server>/library/<library>/book/<id>/<file name>`, which keeps
//! the shape the screens rely on (a file name with its extension at the end, a
//! series inside its library) and opens nothing but that book.

use crate::API_ROOT;
use std::fmt;

const PREFIX: &str = "/@cosmic/";
/// Server name a server uses for itself. Apps replace it with the server's id.
pub const SELF: &str = "self";
/// Library of items that belong to none, such as books added by hand.
pub const NO_LIBRARY: &str = "none";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualPath {
    pub server: String,
    pub target: Target,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Cover {
        file: String,
    },
    Library {
        library: String,
    },
    Series {
        library: String,
        id: String,
    },
    Book {
        library: String,
        id: String,
        file: String,
    },
    Page {
        library: String,
        id: String,
        file: String,
        index: usize,
    },
}

impl VirtualPath {
    pub fn own(target: Target) -> Self {
        Self {
            server: SELF.into(),
            target,
        }
    }

    pub fn is_virtual(path: &str) -> bool {
        path.starts_with(PREFIX)
    }

    pub fn parse(path: &str) -> Option<Self> {
        let (server, rest) = path.strip_prefix(PREFIX)?.split_once('/')?;
        let mut parts = rest.trim_end_matches('/').splitn(6, '/');
        let target = match (parts.next()?, parts.next()?) {
            ("cover", file) if is_safe_name(file) && parts.next().is_none() => Target::Cover {
                file: file.to_string(),
            },
            ("library", library) if is_id(library) => {
                let library = library.to_string();
                match (parts.next(), parts.next(), parts.next(), parts.next()) {
                    (None, ..) => Target::Library { library },
                    (Some("series"), Some(id), None, _) if is_id(id) => Target::Series {
                        library,
                        id: id.to_string(),
                    },
                    (Some("book"), Some(id), Some(file), page) if is_id(id) => {
                        let (id, file) = (id.to_string(), file.to_string());
                        match page {
                            None => Target::Book { library, id, file },
                            Some(name) => Target::Page {
                                library,
                                id,
                                file,
                                index: page_index(name)?,
                            },
                        }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        is_id(server).then(|| Self {
            server: server.to_string(),
            target,
        })
    }

    /// Where the server delivers the bytes behind this path.
    pub fn media_route(&self) -> Option<String> {
        match &self.target {
            Target::Cover { file } => Some(format!("{API_ROOT}/media/cover/{file}")),
            Target::Book { id, .. } => Some(format!("{API_ROOT}/media/book/{id}")),
            Target::Page { id, index, .. } => {
                Some(format!("{API_ROOT}/media/book/{id}/page/{index}"))
            }
            Target::Library { .. } | Target::Series { .. } => None,
        }
    }
}

impl fmt::Display for VirtualPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{PREFIX}{}/", self.server)?;
        match &self.target {
            Target::Cover { file } => write!(f, "cover/{file}"),
            Target::Library { library } => write!(f, "library/{library}"),
            Target::Series { library, id } => write!(f, "library/{library}/series/{id}"),
            Target::Book { library, id, file } => {
                write!(f, "library/{library}/book/{id}/{file}")
            }
            Target::Page {
                library,
                id,
                file,
                index,
            } => write!(
                f,
                "library/{library}/book/{id}/{file}/{}",
                page_name(*index)
            ),
        }
    }
}

/// Name of a page in the listing of a book.
pub fn page_name(index: usize) -> String {
    format!("{index:05}.jpg")
}

fn page_index(name: &str) -> Option<usize> {
    name.split('.').next()?.parse().ok()
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_safe_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\'])
}

/// A file name that fits in one segment of a virtual path and survives the
/// decoding the reader applies to paths.
pub fn display_file_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | '%' | '?' | '#' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(path: &str) -> VirtualPath {
        let parsed = VirtualPath::parse(path).unwrap_or_else(|| panic!("{path} should parse"));
        assert_eq!(parsed.to_string(), path);
        parsed
    }

    #[test]
    fn paths_survive_a_round_trip() {
        roundtrip("/@cosmic/self/library/l1");
        roundtrip("/@cosmic/self/library/l1/series/s1");
        assert_eq!(
            roundtrip("/@cosmic/self/cover/fill_book_a.jpg")
                .media_route()
                .unwrap(),
            "/api/v1/media/cover/fill_book_a.jpg"
        );
        assert_eq!(
            roundtrip("/@cosmic/abc123/library/l1/book/b1/Saga 01.cbz")
                .media_route()
                .unwrap(),
            "/api/v1/media/book/b1"
        );
        assert_eq!(
            roundtrip("/@cosmic/self/library/l1/book/b1/Saga 01.cbz/00012.jpg")
                .media_route()
                .unwrap(),
            "/api/v1/media/book/b1/page/12"
        );
    }

    #[test]
    fn a_book_can_be_opened_as_a_folder() {
        let folder = VirtualPath::parse("/@cosmic/self/library/l1/book/b1/a.cbz/").unwrap();
        assert!(matches!(folder.target, Target::Book { .. }));
    }

    #[test]
    fn anything_else_is_refused() {
        for path in [
            "/etc/passwd",
            "/@cosmic/self/cover/../secret",
            "/@cosmic/self/cover/.env",
            "/@cosmic/self/library/l1/book/../../x/a.cbz",
            "/@cosmic/self/library/l1/book/b1/a.cbz/notapage",
            "/@cosmic/a b/library/l1",
            "/@cosmic/self",
        ] {
            assert_eq!(VirtualPath::parse(path), None, "{path}");
        }
    }

    #[test]
    fn file_names_fit_in_a_url_segment() {
        assert_eq!(display_file_name("a/b 100%?#.cbz"), "a_b 100___.cbz");
    }
}
