import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import type { BookList } from '@/API/ListsAPI';
import type { Shelf } from './homeLayout.ts';
import { isBookItem, type LibraryIndex } from './libraryIndex.ts';
import {
  applySearchFilterSort,
  defaultFilterState,
  type SearchFilterState,
} from './SearchFilterBar.tsx';

type Item = DisplayBook | DisplaySeries;

export const isRead = (item: Item) =>
  isBookItem(item)
    ? item.read
    : item.book_count > 0 && item.read_count >= item.book_count;

const numeric = new Intl.Collator(undefined, { numeric: true });
const byPlace = (a: DisplayBook, b: DisplayBook) =>
  numeric.compare(a.issue_number, b.issue_number) ||
  numeric.compare(a.title, b.title);

/** The first unread book of each series begun, unless one is being read. */
export function nextToRead(books: DisplayBook[]): DisplayBook[] {
  const series = new Map<string, DisplayBook[]>();
  for (const book of books) {
    if (!book.series_id || !book.path) continue;
    const list = series.get(book.series_id);
    if (list) list.push(book);
    else series.set(book.series_id, [book]);
  }
  return [...series.values()].flatMap((all) => {
    if (all.some((b) => b.reading) || !all.some((b) => b.read)) return [];
    return all.sort(byPlace).find((b) => !b.read) ?? [];
  });
}

/** Conditions saved before a filter existed do without it. */
export const conditionsOf = (list: BookList): SearchFilterState => ({
  ...defaultFilterState,
  ...list.filter,
});

export function shelfItems(
  shelf: Shelf,
  library: {
    books: DisplayBook[];
    series: DisplaySeries[];
    reading: DisplayBook[];
  },
  index: LibraryIndex,
  lists: BookList[]
): Item[] {
  const found = (entries: BookList['entries']) => {
    const items = new Map<string, Item>(
      [...library.books, ...library.series].map((i) => [i.id, i])
    );
    return entries.flatMap((e) => items.get(e.item ?? '') ?? []);
  };
  const list = lists.find((l) => l.id === shelf.id);
  switch (shelf.kind) {
    case 'reading':
      return library.reading;
    case 'next':
      return nextToRead(library.books);
    case 'want':
      return found(
        lists.filter((l) => l.want && l.mine).flatMap((l) => l.entries)
      ).filter((i) => !isRead(i));
    case 'list':
      return list ? found(list.entries) : [];
    case 'filter':
      if (!list) return [];
      return applySearchFilterSort<Item>(
        shelf.of === 'books' ? library.books : library.series,
        conditionsOf(list),
        index
      );
  }
}
