import * as React from 'react';
import * as TauriAPI from '@/API/TauriAPI';
import { widgetAfterReading } from '@/lib/homeWidget.ts';
import { rememberPage } from '@/utils/filePositions.ts';

const SAVE_DELAY_MS = 800;

/**
 * Persists the reading position whenever the page changes (slider, thumbnail,
 * swipe, bookmark jump…) — not just on "next". Reaching the last page marks
 * the book as read.
 */
export function useProgressSaver(
  bookId: string | null | undefined,
  page: number,
  lastIndex: number,
  /** The file being read, when no library knows it. */
  filePath?: string | null,
  /** The panel on screen, in guided view. */
  panel: number | null = null
) {
  const pending = React.useRef<{
    page: number;
    panel: number | null;
  } | null>(null);
  const finished = React.useRef(false);

  const flush = React.useCallback(() => {
    const place = pending.current;
    pending.current = null;
    if (!place) return;
    const value = place.page;
    if (!bookId) {
      if (filePath) rememberPage(filePath, value, lastIndex);
      return;
    }
    TauriAPI.updateReadingProgress(bookId, value, lastIndex + 1, place.panel)
      .then(() => widgetAfterReading())
      .catch(() => {});
    if (lastIndex > 0 && value >= lastIndex && !finished.current) {
      finished.current = true;
      TauriAPI.markWhileReading('read', bookId).catch(() => {});
    }
  }, [bookId, filePath, lastIndex]);

  React.useEffect(() => {
    if ((!bookId && !filePath) || lastIndex <= 0) return;
    pending.current = { page, panel };
    const timer = window.setTimeout(flush, SAVE_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [bookId, filePath, page, panel, lastIndex, flush]);

  React.useEffect(() => {
    const onHide = () => {
      if (document.visibilityState === 'hidden') flush();
    };
    document.addEventListener('visibilitychange', onHide);
    window.addEventListener('pagehide', flush);
    return () => {
      document.removeEventListener('visibilitychange', onHide);
      window.removeEventListener('pagehide', flush);
      flush();
    };
  }, [flush]);
}
