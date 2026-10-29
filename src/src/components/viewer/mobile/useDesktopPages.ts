import * as React from 'react';
import { readRemotePage, startSync } from '@/API/SyncAPI';
import type { DesktopReadingSession } from '@/API/desktopStreaming';
import type { BookPages } from '../hooks/useBookPages';

// Stable placeholders reserve space in continuous mode while nearby pages load.
const placeholder = (index: number) =>
  `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="600" height="900"><rect width="600" height="900" fill="#171717"/><text x="300" y="450" fill="#aaa" text-anchor="middle">Loading page ${index + 1}…</text></svg>`)}`;

export function useDesktopPages(
  session: DesktopReadingSession | null,
  index: number
): BookPages {
  const [pages, setPages] = React.useState<string[]>(() =>
    session
      ? Array.from({ length: session.book.page_count }, (_, i) =>
          placeholder(i)
        )
      : []
  );
  const [error, setError] = React.useState<string | null>(null);
  const [attempt, setAttempt] = React.useState(0);
  const cache = React.useRef(new Map<number, string>());
  const pending = React.useRef(new Map<number, Promise<string>>());

  React.useEffect(() => {
    if (session) void startSync().catch(() => {});
  }, [session]);
  React.useEffect(() => {
    if (!session) return;
    let active = true;
    const order = [index, index + 1, index - 1, index + 2, index - 2].filter(
      (i) => i >= 0 && i < session.book.page_count
    );
    (async () => {
      for (const i of order) {
        if (!active || cache.current.has(i)) continue;
        let request = pending.current.get(i);
        if (!request) {
          request = readRemotePage(session.peerId, session.book.id, i);
          pending.current.set(i, request);
          void request.finally(() => pending.current.delete(i)).catch(() => {});
        }
        try {
          const src = await request;
          if (!active) continue;
          cache.current.set(i, src);
          // Keep the current window in memory; older pages can be fetched again.
          for (const key of cache.current.keys())
            if (Math.abs(key - index) > 5) cache.current.delete(key);
          setPages(
            Array.from(
              { length: session.book.page_count },
              (_, n) => cache.current.get(n) ?? placeholder(n)
            )
          );
          setError(null);
        } catch (e) {
          if (active && i === index) {
            setError(String(e));
            break;
          }
        }
      }
    })();
    return () => {
      active = false;
    };
  }, [session, index, attempt]);

  return {
    status: error ? 'error' : 'ready',
    percentage: 100,
    currentFile: '',
    pages,
    error,
    reload: () => {
      setError(null);
      setAttempt((v) => v + 1);
    },
  };
}
