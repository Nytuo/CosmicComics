import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';

/** What filters need to know about an item beyond the item itself. */
export interface LibraryIndex {
  series: Map<string, DisplaySeries>;
  /** Missing issues of each series that lacks some. */
  missing: Map<string, number[]>;
  genres: string[];
}

/** Above this, the numbers are dates or codes rather than issues. */
const MAX_GAP = 500;
/** A run that starts later was most likely not meant to be complete. */
const LATE_START = 10;

const issueOf = (book: DisplayBook): number | null => {
  const text = book.issue_number?.trim();
  if (!text || !/^#?\d+(\.0+)?$/.test(text)) return null;
  return parseInt(text.replace('#', ''), 10);
};

/**
 * Issues between the first and the last one known that are not in the library.
 * The provider's own count or placeholders tell of the ones after the last.
 */
export function missingIssues(
  books: DisplayBook[],
  series?: DisplaySeries | null
): number[] {
  const owned = new Set<number>();
  const expected = new Set<number>();
  for (const book of books) {
    const issue = issueOf(book);
    if (issue === null) continue;
    (book.path && book.path !== 'null' ? owned : expected).add(issue);
  }
  if (owned.size === 0) return [];
  const first = Math.min(...owned);
  const last = Math.max(...owned);
  const start = first <= LATE_START ? Math.min(1, first) : first;
  let end = last;
  // Numbers past the count of volumes are chapters: the count says nothing.
  if (series?.volumes && last <= series.volumes) end = series.volumes;
  if (end - start > MAX_GAP + owned.size) return [];
  const missing = new Set([...expected].filter((n) => !owned.has(n)));
  for (let n = start; n <= end; n++) if (!owned.has(n)) missing.add(n);
  // Issue 0 is a special: its absence is no gap.
  missing.delete(0);
  return [...missing].sort((a, b) => a - b);
}

/** `[3, 7, 8, 9]` → `3, 7–9` */
export function formatRanges(numbers: number[]): string {
  const ranges: [number, number][] = [];
  for (const n of numbers) {
    const last = ranges[ranges.length - 1];
    if (last && last[1] === n - 1) last[1] = n;
    else ranges.push([n, n]);
  }
  return ranges.map(([a, b]) => (a === b ? `${a}` : `${a}–${b}`)).join(', ');
}

export function buildLibraryIndex(
  books: DisplayBook[],
  series: DisplaySeries[]
): LibraryIndex {
  const bySeries = new Map<string, DisplayBook[]>();
  for (const book of books) {
    if (!book.series_id) continue;
    const list = bySeries.get(book.series_id);
    if (list) list.push(book);
    else bySeries.set(book.series_id, [book]);
  }
  const missing = new Map<string, number[]>();
  const genres = new Set<string>();
  for (const s of series) {
    s.genres?.forEach((genre) => genre && genres.add(genre));
    const gaps = missingIssues(bySeries.get(s.id) ?? [], s);
    if (gaps.length > 0) missing.set(s.id, gaps);
  }
  return {
    series: new Map(series.map((s) => [s.id, s])),
    missing,
    genres: [...genres].sort((a, b) => a.localeCompare(b)),
  };
}

const YEAR = /\b(1[89]\d\d|2[01]\d\d)\b/;
const DATE_FIELDS = ['cover_date', 'store_date', 'published_date', 'date'];

export const isBookItem = (
  item: DisplayBook | DisplaySeries
): item is DisplayBook => 'page_count' in item;

/** The series an item is, or belongs to. */
export const seriesOf = (
  item: DisplayBook | DisplaySeries,
  index?: LibraryIndex
): DisplaySeries | undefined =>
  isBookItem(item)
    ? item.series_id
      ? index?.series.get(item.series_id)
      : undefined
    : item;

export function yearOf(
  item: DisplayBook | DisplaySeries,
  index?: LibraryIndex
): number | null {
  const texts = isBookItem(item)
    ? DATE_FIELDS.map((field) => item.extra?.[field])
    : [];
  texts.push(seriesOf(item, index)?.start_date);
  for (const text of texts) {
    const year = typeof text === 'string' && YEAR.exec(text);
    if (year) return Number(year[1]);
  }
  return null;
}
