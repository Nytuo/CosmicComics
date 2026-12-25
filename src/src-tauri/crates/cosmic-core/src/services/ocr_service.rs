//! Reading what is said on a page, with the `tesseract` program.
//!
//! The same steps as the app's own reader (`src/lib/ocr`), so that a page read
//! by the server is like one read on a device: find the bubbles, clean each
//! one, read it on its own.

use anyhow::{bail, Context, Result};
use cosmic_protocol::text::{PageText, TextBlock};
use image::imageops::FilterType;
use image::{GrayImage, ImageFormat, Luma};
use std::io::{Cursor, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const BRIGHT: u8 = 185;
const DARK: u8 = 110;
/// Shares of the page.
const SMALLEST: f32 = 0.0006;
const LARGEST: f32 = 0.25;
/// Share of its rectangle a bubble covers: an oval covers 0.78.
const FULL: f32 = 0.5;
const MOST: usize = 80;
/// Longest side of the copy bubbles are looked for in.
const SEARCH_EDGE: u32 = 1000;
/// Height the letters of a page are brought to: about 30 pixels.
const READ_EDGE: f32 = 2800.0;
const MAX_SCALE: f32 = 3.0;
const MARGIN: u32 = 12;
const LEAST_SURE: f32 = 45.0;

/// The languages `tesseract` has data for. Fails when it is not installed.
pub fn languages(tesseract: &Path) -> Result<Vec<String>> {
    let output = Command::new(tesseract)
        .arg("--list-langs")
        .output()
        .context("Tesseract is not installed")?;
    if !output.status.success() {
        bail!("Tesseract cannot list its languages");
    }
    // A title, then one language per line. Old versions write it all to stderr.
    let said = [output.stdout, output.stderr].concat();
    Ok(String::from_utf8_lossy(&said)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains(' ') && !matches!(*l, "osd" | "snum"))
        .map(str::to_string)
        .collect())
}

/// Written from top to bottom.
fn vertical(lang: &str) -> bool {
    lang.ends_with("_vert")
}

/// What is said on a page, and where.
pub fn read_page(tesseract: &Path, picture: &[u8], lang: &str) -> Result<PageText> {
    let image = image::load_from_memory(picture)?.to_luma8();
    let (w, h) = image.dimensions();
    let shrink = (SEARCH_EDGE as f32 / w.max(h) as f32).min(1.0);
    let small = resized(&image, w as f32 * shrink, h as f32 * shrink);
    let mut blocks = Vec::new();
    for area in find_bubbles(&small) {
        let (text, confidence) = recognize(tesseract, &cut(&image, area, shrink), lang)?;
        // Bold capitals: an I looks like a bar, which nobody says.
        let text = text.trim().replace('|', "I");
        // A window or a cloud, taken for a bubble.
        if confidence < LEAST_SURE || !text.chars().any(char::is_alphabetic) {
            continue;
        }
        let (width, height) = (small.width() as f32, small.height() as f32);
        blocks.push(TextBlock {
            x: area.x as f32 / width,
            y: area.y as f32 / height,
            w: area.w as f32 / width,
            h: area.h as f32 / height,
            text,
        });
    }
    Ok(PageText {
        lang: lang.to_string(),
        blocks,
    })
}

fn resized(image: &GrayImage, width: f32, height: f32) -> GrayImage {
    let width = (width.round() as u32).max(1);
    let height = (height.round() as u32).max(1);
    if (width, height) == image.dimensions() {
        return image.clone();
    }
    image::imageops::resize(image, width, height, FilterType::Triangle)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl Area {
    fn size(&self) -> u32 {
        self.w * self.h
    }

    fn holds(&self, other: &Area) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.w <= self.x + self.w
            && other.y + other.h <= self.y + self.h
    }
}

/// Calls `visit` for the neighbours of every pixel on the stack, as it grows.
fn spread(
    stack: &mut Vec<usize>,
    width: usize,
    length: usize,
    mut visit: impl FnMut(usize, &mut Vec<usize>),
) {
    while let Some(at) = stack.pop() {
        let x = at % width;
        if x > 0 {
            visit(at - 1, stack);
        }
        if x < width - 1 {
            visit(at + 1, stack);
        }
        if at >= width {
            visit(at - width, stack);
        }
        if at + width < length {
            visit(at + width, stack);
        }
    }
}

/// Bubbles and captions: bright patches with dark marks in them.
fn find_bubbles(page: &GrayImage) -> Vec<Area> {
    let (width, height) = (page.width() as usize, page.height() as usize);
    let gray = page.as_raw();
    let total = width * height;
    let mut seen = vec![false; total];
    let mut stack = Vec::new();
    let mut found = Vec::new();

    for start in 0..total {
        if seen[start] || gray[start] < BRIGHT {
            continue;
        }
        let (mut left, mut right, mut top, mut bottom) = (width, 0, height, 0);
        let mut bright = 0usize;
        seen[start] = true;
        stack.push(start);
        while let Some(at) = stack.pop() {
            let (x, y) = (at % width, at / width);
            bright += 1;
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            let mut one = vec![at];
            spread(&mut one, width, total, |next, _| {
                if !seen[next] && gray[next] >= BRIGHT {
                    seen[next] = true;
                    stack.push(next);
                }
            });
        }

        let (w, h) = (right - left + 1, bottom - top + 1);
        let area = (w * h) as f32;
        if area < total as f32 * SMALLEST || area > total as f32 * LARGEST {
            continue;
        }
        // The gutters and the margins.
        if w as f32 > width as f32 * 0.95 || h as f32 > height as f32 * 0.95 {
            continue;
        }
        if w < 10 || h < 8 {
            continue;
        }
        let dark = (top..=bottom)
            .flat_map(|y| (left..=right).map(move |x| y * width + x))
            .filter(|&at| gray[at] < DARK)
            .count() as f32;
        if (bright as f32) < area * FULL {
            continue;
        }
        // Letters take some room, and leave most of it.
        if dark < area * 0.015 || dark > area * 0.5 {
            continue;
        }
        found.push(Area {
            x: left as u32,
            y: top as u32,
            w: w as u32,
            h: h as u32,
        });
    }

    // What is inside a larger one, like the hole of an O, is part of it.
    let mut kept: Vec<Area> = found
        .iter()
        .filter(|a| !found.iter().any(|b| b.size() > a.size() && b.holds(a)))
        .copied()
        .collect();
    kept.sort_by_key(|a| std::cmp::Reverse(a.size()));
    kept.truncate(MOST);
    kept.sort_by_key(|a| (a.y, a.x));
    kept
}

/// Marks the largest bright patch inside the margin: the white of the bubble.
fn largest_patch(image: &GrayImage) -> Vec<bool> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let gray = image.as_raw();
    let margin = MARGIN as usize;
    let inside = |at: usize| {
        let (x, y) = (at % width, at / width);
        x >= margin && x + margin < width && y >= margin && y + margin < height
    };
    let mut marks = vec![0u32; gray.len()];
    let (mut mark, mut best, mut most) = (0, 0, 0);
    let mut stack = Vec::new();
    for start in 0..gray.len() {
        if marks[start] != 0 || gray[start] < BRIGHT || !inside(start) {
            continue;
        }
        mark += 1;
        let mut size = 1;
        marks[start] = mark;
        stack.push(start);
        spread(&mut stack, width, gray.len(), |at, stack| {
            if marks[at] == 0 && gray[at] >= BRIGHT && inside(at) {
                marks[at] = mark;
                size += 1;
                stack.push(at);
            }
        });
        if size > most {
            (best, most) = (mark, size);
        }
    }
    marks.iter().map(|&m| m != 0 && m == best).collect()
}

/// A bubble alone on white: what surrounds it would be read as letters.
fn cut(image: &GrayImage, area: Area, shrink: f32) -> GrayImage {
    let (page_w, page_h) = image.dimensions();
    let x = ((area.x as f32 / shrink) as u32).min(page_w - 1);
    let y = ((area.y as f32 / shrink) as u32).min(page_h - 1);
    let w = ((area.w as f32 / shrink).round() as u32).clamp(1, page_w - x);
    let h = ((area.h as f32 / shrink).round() as u32).clamp(1, page_h - y);
    let scale = (READ_EDGE / page_w.max(page_h) as f32).clamp(1.0, MAX_SCALE);
    let crop = image::imageops::crop_imm(image, x, y, w, h).to_image();
    let crop = resized(&crop, w as f32 * scale, h as f32 * scale);

    let mut out = GrayImage::from_pixel(
        crop.width() + MARGIN * 2,
        crop.height() + MARGIN * 2,
        Luma([255]),
    );
    image::imageops::replace(&mut out, &crop, MARGIN.into(), MARGIN.into());

    let patch = largest_patch(&out);
    let (width, height) = (out.width() as usize, out.height() as usize);
    let margin = MARGIN as usize;
    // Outside the bubble: all that is reached from the edge without crossing its
    // white. A pale sky would pass for a part of it if only darkness counted.
    let mut outside = vec![false; width * height];
    let mut stack = Vec::new();
    let across = (margin..width - margin)
        .flat_map(|i| [margin * width + i, (height - margin - 1) * width + i]);
    let down = (margin..height - margin)
        .flat_map(|i| [i * width + margin, i * width + width - margin - 1]);
    let visit = |at: usize, stack: &mut Vec<usize>, outside: &mut Vec<bool>| {
        if !outside[at] && !patch[at] {
            outside[at] = true;
            stack.push(at);
        }
    };
    for at in across.chain(down) {
        visit(at, &mut stack, &mut outside);
    }
    spread(&mut stack, width, width * height, |at, stack| {
        visit(at, stack, &mut outside)
    });
    for (value, outside) in out.iter_mut().zip(outside) {
        if outside {
            *value = 255;
        }
    }
    out
}

/// The text of one bubble, and how sure of it Tesseract is, out of 100.
fn recognize(tesseract: &Path, bubble: &GrayImage, lang: &str) -> Result<(String, f32)> {
    let mut png = Cursor::new(Vec::new());
    bubble.write_to(&mut png, ImageFormat::Png)?;
    let mut child = Command::new(tesseract)
        // One block of text, by lines or by columns.
        .args(["stdin", "stdout", "-l", lang, "--oem", "1", "--dpi", "300"])
        .args(["--psm", if vertical(lang) { "5" } else { "6" }, "tsv"])
        // One core: the server has readers to answer.
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Tesseract is not installed")?;
    let mut input = child.stdin.take().context("No input for Tesseract")?;
    let png = png.into_inner();
    let written = std::thread::spawn(move || input.write_all(&png));
    let output = child.wait_with_output()?;
    let _ = written.join();
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        bail!("Tesseract failed: {}", said.trim());
    }
    Ok(words(&String::from_utf8_lossy(&output.stdout)))
}

/// Lines of text and mean confidence, from Tesseract's table of words.
fn words(tsv: &str) -> (String, f32) {
    let mut text = String::new();
    let mut line: Option<[&str; 3]> = None;
    let (mut sure, mut count) = (0.0, 0);
    for row in tsv.lines() {
        let cells: Vec<&str> = row.splitn(12, '\t').collect();
        // Level 5 is a word.
        if cells.len() < 12 || cells[0] != "5" || cells[11].trim().is_empty() {
            continue;
        }
        let here = [cells[2], cells[3], cells[4]];
        match line {
            Some(last) if last == here => text.push(' '),
            Some(_) => text.push('\n'),
            None => {}
        }
        line = Some(here);
        text.push_str(cells[11].trim());
        sure += cells[10].parse::<f32>().unwrap_or(0.0).max(0.0);
        count += 1;
    }
    (text, sure / count.max(1) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_put_back_into_lines() {
        let row = |line: u8, conf: u8, word: &str| {
            format!("5\t1\t1\t1\t{line}\t1\t0\t0\t1\t1\t{conf}\t{word}\n")
        };
        let table = [
            "level\n".into(),
            row(1, 90, "WITH"),
            row(1, 70, "GREAT"),
            row(2, 80, "POWER"),
        ];
        assert_eq!(words(&table.concat()), ("WITH GREAT\nPOWER".into(), 80.0));
        assert_eq!(words(""), (String::new(), 0.0));
    }

    #[test]
    fn a_bubble_is_found_and_cleaned() {
        // A white oval with marks in it, on a gray drawing.
        let page = GrayImage::from_fn(400, 600, |x, y| {
            let (dx, dy) = ((x as f32 - 200.0) / 90.0, (y as f32 - 150.0) / 60.0);
            let inside = dx * dx + dy * dy <= 1.0;
            let letters = (160..240).contains(&x) && (140..160).contains(&y) && x % 8 < 3;
            Luma([match (inside, letters) {
                (true, true) => 0,
                (true, false) => 255,
                _ => 140,
            }])
        });
        let found = find_bubbles(&page);
        assert_eq!(found.len(), 1);
        assert!(found[0].x.abs_diff(110) <= 1 && found[0].w.abs_diff(181) <= 2);

        let cleaned = cut(&page, found[0], 1.0);
        // The corner of the drawing around the oval is gone, the letters stay.
        assert_eq!(cleaned.get_pixel(MARGIN + 2, MARGIN + 2).0, [255]);
        assert!(cleaned.pixels().any(|p| p.0[0] < 60));
    }
}
