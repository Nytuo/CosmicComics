//! "Your year in comics": what someone read between January and December.
//!
//! Made on the device or on the reader's own server. Nothing is sent anywhere.

use super::stats_service::{
    add_time, count_labels, longest_streak, parse_time, top_buckets, top_time, StatBook,
};
use crate::models::stats::{Bucket, ReadingSessionRecord, TimeBucket};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Timelike, Utc};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const TOP: usize = 5;
const MAX_SESSION_SECS: i64 = 24 * 3600;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Finished {
    pub title: String,
    pub date: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BusyDay {
    pub date: String,
    pub secs: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct YearInComics {
    pub year: i32,
    /// Years with something read, the last one first.
    pub years: Vec<i32>,
    pub secs: i64,
    pub pages: i64,
    pub finished: i64,
    /// Series opened for the first time that year.
    pub new_series: i64,
    pub active_days: i64,
    pub longest_streak: i64,
    /// Seconds read each month, from January.
    pub months: Vec<i64>,
    pub weekdays: Vec<i64>,
    pub hours: Vec<i64>,
    pub busiest_day: Option<BusyDay>,
    pub longest_session_secs: i64,
    pub top_series: Vec<TimeBucket>,
    pub genres: Vec<Bucket>,
    pub creators: Vec<Bucket>,
    pub first_finished: Option<Finished>,
    pub last_finished: Option<Finished>,
    /// Books rated 5 among those finished.
    pub loved: Vec<String>,
}

fn key(source: &str, server: Option<&String>, book: &str) -> (String, String, String) {
    let server = server.cloned().unwrap_or_default();
    (source.to_string(), server, book.to_string())
}

pub fn year_in_comics(
    books: &[StatBook],
    sessions: &[ReadingSessionRecord],
    year: i32,
    offset_minutes: i32,
) -> YearInComics {
    let local = |t: DateTime<Utc>| t + Duration::minutes(offset_minutes as i64);
    let by_key: HashMap<_, &StatBook> = books
        .iter()
        .map(|b| (key(&b.source, b.server_id.as_ref(), &b.book_ref), b))
        .collect();

    let mut out = YearInComics {
        year,
        months: vec![0; 12],
        weekdays: vec![0; 7],
        hours: vec![0; 24],
        ..Default::default()
    };
    let mut years = BTreeSet::new();
    let mut days: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let mut series_time = HashMap::new();
    let mut series_since: HashMap<String, i32> = HashMap::new();
    // When each book was first finished, whatever the year.
    let mut finished: HashMap<_, (DateTime<Utc>, String)> = HashMap::new();

    for s in sessions {
        let Some(start) = parse_time(&s.started_at) else {
            continue;
        };
        let secs = s.duration_secs.clamp(0, MAX_SESSION_SECS);
        if secs == 0 && s.pages_read <= 0 {
            continue;
        }
        let at = local(start);
        years.insert(at.year());
        let series = s.series_title.as_deref().map(str::trim);
        let series = series.filter(|t| !t.is_empty()).unwrap_or(&s.title);
        series_since
            .entry(series.to_lowercase())
            .and_modify(|y| *y = (*y).min(at.year()))
            .or_insert(at.year());
        if s.completed {
            let book = key(&s.source, s.server_id.as_ref(), &s.book_ref);
            finished
                .entry(book)
                .and_modify(|(t, _)| *t = (*t).min(start))
                .or_insert((start, s.title.clone()));
        }
        if at.year() != year {
            continue;
        }
        out.secs += secs;
        out.pages += s.pages_read.max(0);
        out.months[at.month0() as usize] += secs;
        out.weekdays[at.weekday().num_days_from_monday() as usize] += secs;
        out.hours[at.hour() as usize] += secs;
        out.longest_session_secs = out.longest_session_secs.max(secs);
        *days.entry(at.date_naive()).or_default() += secs;
        add_time(&mut series_time, series, secs);
    }
    // Servers that only tell when a book was last read.
    for b in books.iter().filter(|b| b.source != "local" && b.read) {
        if let Some(at) = b.last_read_at {
            years.insert(local(at).year());
            let book = key(&b.source, b.server_id.as_ref(), &b.book_ref);
            finished.entry(book).or_insert((at, b.title.clone()));
        }
    }

    let mut read: Vec<_> = finished
        .into_iter()
        .filter(|(_, (at, _))| local(*at).year() == year)
        .collect();
    read.sort_by(|(_, a), (_, b)| a.cmp(b));
    let known: Vec<&StatBook> = read
        .iter()
        .filter_map(|(key, _)| by_key.get(key).copied())
        .collect();
    let told = |(_, (at, title)): &(_, (DateTime<Utc>, String))| Finished {
        title: title.clone(),
        date: local(*at).format("%Y-%m-%d").to_string(),
    };

    out.years = years.into_iter().rev().collect();
    out.finished = read.len() as i64;
    out.first_finished = read.first().map(told);
    out.last_finished = read.last().map(told);
    out.new_series = series_since.values().filter(|y| **y == year).count() as i64;
    let active: BTreeSet<NaiveDate> = days.keys().copied().collect();
    out.active_days = active.len() as i64;
    out.longest_streak = longest_streak(&active);
    out.busiest_day = days
        .iter()
        .max_by_key(|(_, secs)| **secs)
        .map(|(date, secs)| BusyDay {
            date: date.format("%Y-%m-%d").to_string(),
            secs: *secs,
        });
    out.top_series = top_time(series_time, TOP);
    let words = |of: fn(&StatBook) -> &Vec<String>| {
        let all = known.iter().flat_map(|b| of(b).iter().map(String::as_str));
        top_buckets(count_labels(all), TOP)
    };
    out.genres = words(|b| &b.genres);
    out.creators = words(|b| &b.creators);
    let mut seen = HashSet::new();
    out.loved = known
        .iter()
        .filter(|b| b.rating.is_some_and(|r| r >= 5) && seen.insert(&b.title))
        .map(|b| b.title.clone())
        .take(TOP)
        .collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(book: &str, start: &str, secs: i64, completed: bool) -> ReadingSessionRecord {
        serde_json::from_value(serde_json::json!({
            "session_id": format!("{book}{start}"), "source": "local", "book_ref": book,
            "title": book, "series_title": book.split(' ').next(), "started_at": start,
            "ended_at": start, "duration_secs": secs, "pages_read": 10, "page_count": 20,
            "completed": completed,
        }))
        .unwrap()
    }

    #[test]
    fn a_year_holds_only_what_was_read_in_it() {
        let books = [StatBook {
            source: "local".into(),
            book_ref: "Saga 2".into(),
            title: "Saga 2".into(),
            genres: vec!["Space".into()],
            rating: Some(5),
            read: true,
            ..Default::default()
        }];
        let sessions = [
            session("Saga 1", "2024-05-01T10:00:00Z", 600, true),
            // Read again: it was finished the year before.
            session("Saga 1", "2025-02-01T10:00:00Z", 600, true),
            session("Saga 2", "2025-02-02T10:00:00Z", 1200, true),
            // Still December where the reader is.
            session("Bone 1", "2026-01-01T01:00:00Z", 60, false),
        ];
        let year = year_in_comics(&books, &sessions, 2025, -120);
        assert_eq!(year.years, [2025, 2024]);
        assert_eq!((year.secs, year.pages, year.finished), (1860, 30, 1));
        assert_eq!((year.active_days, year.longest_streak), (3, 2));
        assert_eq!((year.months[1], year.months[11]), (1800, 60));
        assert_eq!(year.new_series, 1);
        assert_eq!(year.top_series[0].key, "Saga");
        assert_eq!(year.first_finished.unwrap().title, "Saga 2");
        assert_eq!(year.busiest_day.unwrap().date, "2025-02-02");
        assert_eq!((year.genres.len(), year.loved.len()), (1, 1));

        let nothing = year_in_comics(&[], &[], 2025, 0);
        assert_eq!(nothing.finished, 0);
        assert!(nothing.busiest_day.is_none());
    }
}
