//! Finding the panels of a page without any model, so that the server and
//! phones can do it too.
//!
//! The gutter is what can be reached from the edges of the page without leaving
//! its color. Whatever is left in one piece is a panel, or several that a
//! speech balloon joins: those are cut where hardly anything crosses.

use anyhow::Result;
use image::imageops::FilterType;
use image::GrayImage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Side of the copy that is looked at. Gutters are still a few pixels wide.
const SIDE: u32 = 700;
/// How far from the color of the gutter a pixel still belongs to it.
const TOLERANCE: u8 = 26;
/// Share of the page below which something is not a panel.
const SMALLEST: f32 = 0.012;
/// Share of a line that a balloon may cover for a cut to go through it.
const CROSSED: f32 = 0.12;
const MOST_PANELS: usize = 40;

/// Where a panel is, in shares of the page: sizes differ between devices.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl Rect {
    fn width(&self) -> usize {
        self.right - self.left
    }
    fn height(&self) -> usize {
        self.bottom - self.top
    }
    fn area(&self) -> usize {
        self.width() * self.height()
    }
    fn shared(&self, other: &Rect) -> usize {
        let w = self
            .right
            .min(other.right)
            .saturating_sub(self.left.max(other.left));
        let h = self
            .bottom
            .min(other.bottom)
            .saturating_sub(self.top.max(other.top));
        w * h
    }
    fn with(&self, other: &Rect) -> Rect {
        Rect {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// The panels of a page, in no particular order. None when the page is a single
/// picture, or cannot be told apart.
pub fn detect(bytes: &[u8]) -> Result<Vec<Panel>> {
    let image = image::load_from_memory(bytes)?;
    let small = image.resize(SIDE, SIDE, FilterType::Triangle).to_luma8();
    Ok(find(&small))
}

fn find(page: &GrayImage) -> Vec<Panel> {
    let (w, h) = (page.width() as usize, page.height() as usize);
    if w < 32 || h < 32 {
        return Vec::new();
    }
    // Pages are cut unevenly: the very edge may be a line of another color.
    let candidates = edge_colors(page);
    let found = candidates
        .into_iter()
        .map(|color| panels_on(page, color))
        .max_by_key(Vec::len)
        .unwrap_or_default();
    if found.len() < 2 || found.len() > MOST_PANELS {
        return Vec::new();
    }
    found
        .into_iter()
        .map(|r| Panel {
            x: r.left as f32 / w as f32,
            y: r.top as f32 / h as f32,
            w: r.width() as f32 / w as f32,
            h: r.height() as f32 / h as f32,
        })
        .collect()
}

/// The colors gutters may have: the usual one along the edges, white and black.
fn edge_colors(page: &GrayImage) -> Vec<u8> {
    let (w, h) = page.dimensions();
    let mut counts = [0usize; 16];
    let mut sums = [0usize; 16];
    let across = (0..w).flat_map(|x| [(x, 2), (x, h - 3)]);
    let down = (0..h).flat_map(|y| [(2, y), (w - 3, y)]);
    for (x, y) in across.chain(down) {
        let value = page.get_pixel(x, y).0[0];
        counts[value as usize / 16] += 1;
        sums[value as usize / 16] += value as usize;
    }
    let most = (0..16).max_by_key(|i| counts[*i]).unwrap_or(15);
    let usual = (sums[most] / counts[most].max(1)) as u8;
    let mut colors = vec![usual];
    colors.extend(
        [250u8, 5]
            .into_iter()
            .filter(|c| c.abs_diff(usual) > TOLERANCE),
    );
    colors
}

fn panels_on(page: &GrayImage, color: u8) -> Vec<Rect> {
    let (w, h) = (page.width() as usize, page.height() as usize);
    let like: Vec<bool> = page
        .pixels()
        .map(|p| p.0[0].abs_diff(color) <= TOLERANCE)
        .collect();
    let mut gutter = vec![false; w * h];
    let edges = (0..w)
        .flat_map(|x| [x, x + w, x + (h - 1) * w, x + (h - 2) * w])
        .chain((0..h).flat_map(|y| [y * w, y * w + 1, y * w + w - 1, y * w + w - 2]));
    for start in edges {
        flood(start, w, h, &like, &mut gutter);
    }

    let inked: Vec<bool> = gutter.iter().map(|g| !g).collect();
    let smallest = (SMALLEST * (w * h) as f32) as usize;
    let mut seen = vec![false; w * h];
    let mut panels = Vec::new();
    for start in 0..w * h {
        let Some(piece) = flood(start, w, h, &inked, &mut seen) else {
            continue;
        };
        if piece.area() >= smallest {
            cut(piece, w, &gutter, smallest, 0, &mut panels);
        }
    }
    merge(&mut panels);
    // Titles, page numbers and stray lines.
    panels.retain(|p| p.width() * 14 >= w && p.height() * 18 >= h);
    panels
}

/// Marks everything of `area` connected to `start`, and tells where it is.
fn flood(start: usize, w: usize, h: usize, area: &[bool], seen: &mut [bool]) -> Option<Rect> {
    if !area[start] || seen[start] {
        return None;
    }
    let mut found = Rect {
        left: w,
        top: h,
        right: 0,
        bottom: 0,
    };
    let mut stack = vec![start];
    seen[start] = true;
    while let Some(at) = stack.pop() {
        let (x, y) = (at % w, at / w);
        found = found.with(&Rect {
            left: x,
            top: y,
            right: x + 1,
            bottom: y + 1,
        });
        let around = [
            (x > 0).then(|| at - 1),
            (x + 1 < w).then_some(at + 1),
            (y > 0).then(|| at.wrapping_sub(w)),
            (y + 1 < h).then_some(at + w),
        ];
        for next in around.into_iter().flatten() {
            if area[next] && !seen[next] {
                seen[next] = true;
                stack.push(next);
            }
        }
    }
    Some(found)
}

/// Splits a piece along the gutters that go nearly all the way through it.
fn cut(piece: Rect, w: usize, gutter: &[bool], smallest: usize, depth: u8, out: &mut Vec<Rect>) {
    if depth < 6 && piece.area() >= smallest * 2 {
        for across in [true, false] {
            if let Some((end, start)) = opening(&piece, w, gutter, across) {
                let (mut first, mut second) = (piece, piece);
                if across {
                    (first.bottom, second.top) = (end, start);
                } else {
                    (first.right, second.left) = (end, start);
                }
                if first.area() >= smallest && second.area() >= smallest {
                    cut(first, w, gutter, smallest, depth + 1, out);
                    cut(second, w, gutter, smallest, depth + 1, out);
                    return;
                }
            }
        }
    }
    out.push(piece);
}

/// The widest run of lines that are nearly all gutter, away from the edges.
fn opening(piece: &Rect, w: usize, gutter: &[bool], across: bool) -> Option<(usize, usize)> {
    let (from, to, low, high) = if across {
        (piece.top, piece.bottom, piece.left, piece.right)
    } else {
        (piece.left, piece.right, piece.top, piece.bottom)
    };
    let margin = (to - from) / 12;
    let allowed = ((high - low) as f32 * CROSSED) as usize;
    let mut best: Option<(usize, usize)> = None;
    let mut run = None;
    for line in from + margin..=to - margin {
        let open = line < to - margin && {
            let inked = |i: &usize| !gutter[if across { line * w + i } else { i * w + line }];
            (low..high).filter(inked).count() <= allowed
        };
        match (open, run) {
            (true, None) => run = Some(line),
            (false, Some(start)) => {
                if line - start >= 2 && best.is_none_or(|(a, b)| line - start > b - a) {
                    best = Some((start, line));
                }
                run = None;
            }
            _ => {}
        }
    }
    best
}

/// Joins what overlaps: a balloon over its panel, a figure stepping out of it.
fn merge(panels: &mut Vec<Rect>) {
    'again: loop {
        for a in 0..panels.len() {
            for b in a + 1..panels.len() {
                let smaller = panels[a].area().min(panels[b].area());
                if panels[a].shared(&panels[b]) * 2 > smaller {
                    let other = panels.remove(b);
                    panels[a] = panels[a].with(&other);
                    continue 'again;
                }
            }
        }
        return;
    }
}

/// Puts panels in the order they are read: rows first, then along each row.
pub fn in_order(panels: &[Panel], rtl: bool) -> Vec<Panel> {
    if panels.len() < 2 {
        return panels.to_vec();
    }
    for across in [true, false] {
        if let Some((mut first, mut second)) = split(panels, across) {
            if !across && rtl {
                std::mem::swap(&mut first, &mut second);
            }
            let mut ordered = in_order(&first, rtl);
            ordered.extend(in_order(&second, rtl));
            return ordered;
        }
    }
    // Nothing separates them: by height, then side.
    let mut ordered = panels.to_vec();
    let side = |p: &Panel| if rtl { -(p.x + p.w) } else { p.x };
    ordered.sort_by(|a, b| (a.y + side(a) * 0.5).total_cmp(&(b.y + side(b) * 0.5)));
    ordered
}

/// The first line that leaves panels on both sides, crossing none by much.
fn split(panels: &[Panel], across: bool) -> Option<(Vec<Panel>, Vec<Panel>)> {
    let span = |p: &Panel| if across { (p.y, p.h) } else { (p.x, p.w) };
    let mut lines: Vec<f32> = panels.iter().map(|p| span(p).0).collect();
    lines.sort_by(f32::total_cmp);
    lines.into_iter().find_map(|line| {
        let (before, after): (Vec<Panel>, Vec<Panel>) = panels
            .iter()
            .partition(|p| span(p).0 + span(p).1 / 2.0 < line);
        let clean = before.iter().all(|p| span(p).0 + span(p).1 * 0.9 <= line)
            && after.iter().all(|p| span(p).0 + span(p).1 * 0.1 >= line);
        (clean && !before.is_empty() && !after.is_empty()).then_some((before, after))
    })
}

/// Panels already found, one file per version of a book.
pub struct PanelStore {
    dir: PathBuf,
    /// The book open now, so that its file is not read for every page.
    open: Mutex<Option<(String, BTreeMap<usize, Vec<Panel>>)>>,
}

impl PanelStore {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            open: Mutex::new(None),
        }
    }

    fn file(&self, book: &str) -> PathBuf {
        self.dir.join(format!("{book}.json"))
    }

    fn with<T>(&self, book: &str, f: impl FnOnce(&mut BTreeMap<usize, Vec<Panel>>) -> T) -> T {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if open.as_ref().is_none_or(|(id, _)| id != book) {
            let known = fs::read(self.file(book)).ok();
            let known = known.and_then(|raw| serde_json::from_slice(&raw).ok());
            *open = Some((book.to_string(), known.unwrap_or_default()));
        }
        f(&mut open.as_mut().expect("just opened").1)
    }

    pub fn get(&self, book: &str, page: usize) -> Option<Vec<Panel>> {
        self.with(book, |pages| pages.get(&page).cloned())
    }

    pub fn put(&self, book: &str, page: usize, panels: Vec<Panel>) -> Result<()> {
        // Written while the book is held: an older copy must not land last.
        self.with(book, |pages| {
            pages.insert(page, panels);
            let raw = serde_json::to_vec(pages)?;
            fs::create_dir_all(&self.dir)?;
            let tmp = self.dir.join(format!("{book}.{page}.tmp"));
            fs::write(&tmp, raw)?;
            Ok(fs::rename(tmp, self.file(book))?)
        })
    }

    pub fn clear(&self) {
        *self.open.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Changes when the file does, so that a replaced book is looked at again.
pub fn version(path: &Path) -> Result<String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let meta = fs::metadata(path)?;
    let mut hash = DefaultHasher::new();
    (path, meta.len(), meta.modified().ok()).hash(&mut hash);
    Ok(format!("{:016x}", hash.finish()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    fn page(background: u8, boxes: &[(u32, u32, u32, u32)]) -> GrayImage {
        let mut page = GrayImage::from_pixel(460, 700, Luma([background]));
        for (n, &(x, y, w, h)) in boxes.iter().enumerate() {
            for (px, py) in (x..x + w).flat_map(|px| (y..y + h).map(move |py| (px, py))) {
                let edge = px == x || py == y || px == x + w - 1 || py == y + h - 1;
                // Drawings hold every color, the gutter's included.
                let value = if edge {
                    255 - background
                } else {
                    (px * 7 + py * 3 + n as u32 * 40) as u8
                };
                page.put_pixel(px, py, Luma([value]));
            }
        }
        page
    }

    const LAYOUT: [(u32, u32, u32, u32); 4] = [
        (20, 20, 200, 200),
        (235, 20, 205, 200),
        (20, 235, 420, 180),
        (20, 430, 420, 250),
    ];

    fn corners(panels: &[Panel]) -> Vec<(i32, i32)> {
        let at = |p: &Panel| ((p.x * 46.0).round() as i32, (p.y * 70.0).round() as i32);
        panels.iter().map(at).collect()
    }

    #[test]
    fn panels_are_found_and_read_in_order() {
        for background in [255, 0, 238] {
            let found = find(&page(background, &LAYOUT));
            assert_eq!(
                corners(&in_order(&found, false)),
                [(2, 2), (24, 2), (2, 24), (2, 43)]
            );
            assert_eq!(
                corners(&in_order(&found, true)),
                [(24, 2), (2, 2), (2, 24), (2, 43)]
            );
        }
    }

    #[test]
    fn a_balloon_does_not_join_two_panels() {
        let mut page = page(255, &LAYOUT);
        for (x, y) in (60..100).flat_map(|x| (210..250).map(move |y| (x, y))) {
            page.put_pixel(x, y, Luma([90]));
        }
        assert_eq!(find(&page).len(), 4);
    }

    #[test]
    fn a_picture_on_the_whole_page_has_no_panels() {
        let art = GrayImage::from_fn(460, 700, |x, y| Luma([(x * y / 90 + x) as u8]));
        assert!(find(&art).is_empty());
        assert!(find(&page(255, &[(20, 20, 420, 660)])).is_empty());
        assert!(find(&page(255, &[])).is_empty());
    }

    #[test]
    fn a_tall_panel_is_read_with_its_row() {
        let tall = [
            (20, 20, 200, 400),
            (235, 20, 205, 190),
            (235, 225, 205, 195),
            (20, 435, 420, 245),
        ];
        let found = find(&page(255, &tall));
        assert_eq!(
            corners(&in_order(&found, false)),
            [(2, 2), (24, 2), (24, 23), (2, 44)]
        );
        assert_eq!(
            corners(&in_order(&found, true)),
            [(24, 2), (24, 23), (2, 2), (2, 44)]
        );
    }

    #[test]
    fn found_panels_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let panel = Panel {
            x: 0.0,
            y: 0.5,
            w: 1.0,
            h: 0.5,
        };
        let store = PanelStore::new(dir.path().join("panels"));
        store.put("book", 3, vec![panel]).unwrap();
        store.put("other", 0, vec![]).unwrap();
        let again = PanelStore::new(dir.path().join("panels"));
        assert_eq!(again.get("book", 3), Some(vec![panel]));
        assert_eq!(again.get("book", 4), None);
        assert_eq!(again.get("other", 0), Some(vec![]));
    }
}
