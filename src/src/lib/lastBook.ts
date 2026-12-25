import * as React from 'react';
import type { DisplayBook } from '@/interfaces/IDisplayBook.ts';
import * as JellyfinAPI from '@/API/JellyfinAPI';
import { jellyfinRef } from '@/API/jellyfinLibrary.ts';
import { lastReadId } from '@/lib/lastRead.ts';
import { IS_WEB } from '@/lib/platform.tsx';

/** The little that is needed to open a book again. */
type LastBook = Pick<DisplayBook, 'id' | 'title' | 'path' | 'extra'>;

const KEY = 'reading.resume';
const listeners = new Set<() => void>();

// Kept between starts, so that the button is there before the library is
// loaded. Not in a browser, which several readers may share.
function stored(): LastBook | null {
  if (IS_WEB) return null;
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? 'null');
  } catch {
    return null;
  }
}

let current: LastBook | null = stored();

/** Puts the book read last before the others. */
export function lastFirst(reading: DisplayBook[]): DisplayBook[] {
  const last = lastReadId();
  return [...reading].sort(
    (a, b) => Number(b.id === last) - Number(a.id === last)
  );
}

/** Says which books are being read, the last one first. */
export function setReadingNow(reading: DisplayBook[]) {
  const book = reading[0];
  current = book
    ? { id: book.id, title: book.title, path: book.path, extra: book.extra }
    : null;
  if (!IS_WEB) {
    if (current) localStorage.setItem(KEY, JSON.stringify(current));
    else localStorage.removeItem(KEY);
  }
  listeners.forEach((changed) => changed());
}

/** The book to go on with, if one is being read. */
export function useLastBook(): LastBook | null {
  return React.useSyncExternalStore(
    (changed) => {
      listeners.add(changed);
      return () => listeners.delete(changed);
    },
    () => current
  );
}

/** Opens a book where it was left. Fails when Jellyfin cannot give it. */
export async function resumeBook(book: LastBook) {
  const ref = jellyfinRef(book as DisplayBook);
  if (ref) {
    const prepared = await JellyfinAPI.prepareBook(ref.serverId, ref.itemId);
    JellyfinAPI.openInViewer(prepared, {
      serverId: ref.serverId,
      itemId: ref.itemId,
      title: book.title,
      seriesName: null,
      format: prepared.format,
    });
    return;
  }
  localStorage.setItem('currentBook', book.path);
  // A place left by a bookmark would win over the saved one.
  localStorage.removeItem('currentPage');
  localStorage.removeItem('currentFraction');
  window.location.href = '/viewer';
}
