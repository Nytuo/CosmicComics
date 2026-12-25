import { isIncognito } from '@/lib/incognito.ts';

const KEY = 'reading.last';

export const lastReadId = (): string | null => localStorage.getItem(KEY);

/** Remembers the book being read, unless it must leave no trace. */
export function rememberRead(bookId: string) {
  if (!isIncognito()) localStorage.setItem(KEY, bookId);
}
