//! Turns Jellyfin items into the books the shared statistics engine counts.

use crate::services::jellyfin_service::JellyfinItem;
use crate::services::stats_service::{parse_time, StatBook};

pub fn stat_book(
    server_id: &str,
    server_name: &str,
    item: &JellyfinItem,
    library_series: Option<&str>,
) -> StatBook {
    let parent_folder = item.path.as_deref().and_then(|path| {
        let mut parts = path.rsplit(['/', '\\']);
        parts.next()?;
        parts.next().map(str::to_string)
    });
    StatBook {
        source: "jellyfin".into(),
        server_id: Some(server_id.into()),
        source_label: server_name.into(),
        book_ref: format!("jf:{server_id}:{}", item.id),
        title: item.name.clone(),
        series: item
            .series_name
            .clone()
            .or(parent_folder)
            .filter(|s| !s.trim().is_empty() && Some(s.as_str()) != library_series),
        format: item.format.clone().unwrap_or_default(),
        read: item.played,
        reading: item.resume_page > 0 && !item.played,
        favorite: item.favorite,
        rating: None,
        pages: 0,
        size_bytes: item.size.unwrap_or(0),
        genres: item.genres.clone(),
        creators: item
            .people
            .iter()
            .filter(|p| {
                let role = p.role.to_lowercase();
                role.is_empty() || role.contains("writer") || role.contains("author")
            })
            .map(|p| p.name.clone())
            .collect(),
        added_at: item.date_created.as_deref().and_then(parse_time),
        last_read_at: item.last_played.as_deref().and_then(parse_time),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jellyfin_items_become_stat_books() {
        use crate::services::jellyfin_service::JellyfinPerson;
        let item = JellyfinItem {
            id: "i1".into(),
            name: "Saga 01".into(),
            path: Some("/media/Comics/Saga/Saga 01.cbz".into()),
            format: Some("cbz".into()),
            played: true,
            size: Some(2048),
            genres: vec!["Fantasy".into()],
            people: vec![
                JellyfinPerson {
                    name: "Brian".into(),
                    role: "Writer".into(),
                },
                JellyfinPerson {
                    name: "Fiona".into(),
                    role: "Penciller".into(),
                },
            ],
            date_created: Some("2026-01-02T03:04:05.1234567Z".into()),
            last_played: Some("2026-09-01T10:00:00.0000000Z".into()),
            ..Default::default()
        };
        let stat = stat_book("s1", "Home", &item, Some("Comics"));
        assert_eq!(stat.book_ref, "jf:s1:i1");
        assert_eq!(stat.series.as_deref(), Some("Saga"));
        assert_eq!(stat.creators, vec!["Brian".to_string()]);
        assert!(stat.read && !stat.reading);
        assert_eq!(stat.size_bytes, 2048);
        assert_eq!(stat.added_at, Some(parse_time("2026-01-02T03:04:05.1234567Z").unwrap()));
        assert_eq!(stat.last_read_at, Some(parse_time("2026-09-01T10:00:00Z").unwrap()));

        let loose = JellyfinItem {
            path: Some("/media/Comics/Loose.cbz".into()),
            ..item
        };
        assert_eq!(
            stat_book("s1", "Home", &loose, Some("Comics")).series,
            None,
            "a book directly in the library has no series"
        );
    }
}
