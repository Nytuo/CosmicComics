import * as React from 'react';
import * as TauriAPI from '@/API/TauriAPI';

export interface PageBookmark {
  id: string;
  page: number;
}

export function useBookmarks(
  bookId: string | null | undefined,
  storageKey?: string
) {
  const [bookmarks, setBookmarks] = React.useState<PageBookmark[]>([]);

  const refresh = React.useCallback(async () => {
    if (storageKey) {
      try {
        const pages: number[] = JSON.parse(
          localStorage.getItem(storageKey) ?? '[]'
        );
        setBookmarks(
          pages
            .filter(Number.isInteger)
            .map((page) => ({ id: String(page), page }))
            .sort((a, b) => a.page - b.page)
        );
      } catch {
        setBookmarks([]);
      }
      return;
    }
    if (!bookId) {
      setBookmarks([]);
      return;
    }
    try {
      const all = await TauriAPI.getBookmarks(bookId);
      setBookmarks(
        all
          .map((b) => ({ id: b.id, page: b.page }))
          .sort((a, b) => a.page - b.page)
      );
    } catch {
      setBookmarks([]);
    }
  }, [bookId, storageKey]);

  React.useEffect(() => {
    refresh();
  }, [refresh]);

  const has = React.useCallback(
    (page: number) => bookmarks.some((b) => b.page === page),
    [bookmarks]
  );

  const toggle = React.useCallback(
    async (page: number) => {
      const existing = bookmarks.find((b) => b.page === page);
      if (storageKey) {
        const next = existing
          ? bookmarks.filter((b) => b.page !== page)
          : [...bookmarks, { id: String(page), page }];
        localStorage.setItem(
          storageKey,
          JSON.stringify(next.map((b) => b.page))
        );
        await refresh();
        return !existing;
      }
      if (!bookId) return false;
      if (existing) {
        await TauriAPI.deleteBookmark(existing.id);
      } else {
        await TauriAPI.createBookmark(bookId, page);
      }
      await refresh();
      return !existing;
    },
    [bookId, storageKey, bookmarks, refresh]
  );

  const remove = React.useCallback(
    async (id: string) => {
      if (storageKey) {
        localStorage.setItem(
          storageKey,
          JSON.stringify(
            bookmarks.filter((b) => b.id !== id).map((b) => b.page)
          )
        );
        await refresh();
        return;
      }
      await TauriAPI.deleteBookmark(id);
      await refresh();
    },
    [refresh, storageKey, bookmarks]
  );

  return { bookmarks, has, toggle, remove, enabled: !!bookId || !!storageKey };
}
