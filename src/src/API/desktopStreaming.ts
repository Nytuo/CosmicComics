import type { StreamBook } from './SyncAPI';

export interface DesktopReadingSession {
  peerId: string;
  peerName: string;
  book: StreamBook;
}

const READER_KEY = 'desktop.streaming.reader';
export const DESKTOP_SOURCE_KEY = 'desktop.streaming.source';

export function readDesktopSession(): DesktopReadingSession | null {
  try {
    const value = JSON.parse(sessionStorage.getItem(READER_KEY) ?? 'null');
    return value?.peerId && value?.book?.id && value.book.page_count > 0
      ? value
      : null;
  } catch {
    return null;
  }
}

export function openDesktopBook(
  peerId: string,
  peerName: string,
  book: StreamBook
) {
  sessionStorage.setItem(
    READER_KEY,
    JSON.stringify({ peerId, peerName, book })
  );
  sessionStorage.setItem(DESKTOP_SOURCE_KEY, peerId);
  localStorage.removeItem('currentBook');
  localStorage.removeItem('currentPage');
  localStorage.removeItem('jellyfinSession');
  window.location.href = '/viewer';
}

export function clearDesktopSession() {
  sessionStorage.removeItem(READER_KEY);
}
