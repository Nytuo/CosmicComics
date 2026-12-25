import type { DisplayBook } from '@/interfaces/IDisplayBook.ts';
import * as TextAPI from '@/API/TextAPI';
import { imagesOf } from './bookImages.ts';
import { readPage, stopReading } from './readPage.ts';

/** Reads the words of many books, one page after the other. */

export interface ReadingState {
  running: boolean;
  /** Books done, among `total`. */
  done: number;
  total: number;
  title: string;
  page: number;
  pages: number;
  failed: number;
}

const IDLE: ReadingState = {
  running: false,
  done: 0,
  total: 0,
  title: '',
  page: 0,
  pages: 0,
  failed: 0,
};

let state = IDLE;
let stop: AbortController | null = null;
const listeners = new Set<() => void>();

const change = (next: Partial<ReadingState>) => {
  state = { ...state, ...next };
  listeners.forEach((listener) => listener());
};

export const readingState = () => state;
export const onReadingState = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export const stopLibrary = () => stop?.abort();

/** Books made of pictures: the text of the others is searched as it is. */
export const isPictures = (book: DisplayBook) =>
  !!book.path && !/\.(epub|ebook|pdf)$/i.test(book.path);

export async function readLibrary(books: DisplayBook[], lang: string) {
  if (state.running) return;
  const mine = new AbortController();
  stop = mine;
  change({ ...IDLE, running: true, total: books.length });
  try {
    const known = new Map(
      (await TextAPI.getTextCoverage()).map((c) => [
        c.book_id,
        new Set(c.pages),
      ])
    );
    for (const book of books) {
      change({ title: book.title, page: 0, pages: 0 });
      const read = known.get(book.id);
      try {
        // Known to be complete: not even opened.
        if (!read || !book.page_count || read.size < book.page_count) {
          const images = await imagesOf(book.path);
          change({ pages: images.count });
          for (let page = 0; page < images.count; page++) {
            mine.signal.throwIfAborted();
            change({ page });
            if (read?.has(page)) continue;
            const text = await readPage(
              await images.load(page),
              lang,
              mine.signal
            );
            await TextAPI.savePageText(book.id, page, text);
          }
        }
      } catch (e) {
        if (mine.signal.aborted) break;
        console.warn(`Could not read ${book.title}:`, e);
        change({ failed: state.failed + 1 });
      }
      change({ done: state.done + 1 });
    }
  } finally {
    change({ running: false, title: '' });
    await stopReading();
  }
}
