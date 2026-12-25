import * as React from 'react';
import { useTranslation } from 'react-i18next';
import type { Book } from 'epubjs';
import { Input } from '@/components/ui/input.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import { MAX_FOUND, searchBook, type Found } from './search.ts';

const TYPING_MS = 350;

export default function SearchPanel({
  book,
  chapterOf,
  query,
  onQuery,
  onPick,
}: {
  book: Book;
  chapterOf: (href: string) => string;
  /** Kept by the reader, so that reopening the panel shows the same search. */
  query: string;
  onQuery: (query: string) => void;
  onPick: (cfi: string) => void;
}) {
  const { t } = useTranslation();
  const [found, setFound] = React.useState<Found[]>([]);
  const [busy, setBusy] = React.useState(false);

  React.useEffect(() => {
    setFound([]);
    if (query.trim().length < 2) return;
    const controller = new AbortController();
    const timer = window.setTimeout(async () => {
      setBusy(true);
      await searchBook(
        book,
        query,
        chapterOf,
        (more) => setFound((all) => [...all, ...more]),
        controller.signal
      );
      if (!controller.signal.aborted) setBusy(false);
    }, TYPING_MS);
    return () => {
      controller.abort();
      window.clearTimeout(timer);
      setBusy(false);
    };
  }, [book, query, chapterOf]);

  return (
    <div className="space-y-3 px-4 pb-6">
      <Input
        type="search"
        autoFocus
        value={query}
        onChange={(e) => onQuery(e.target.value)}
        placeholder={t('epub_search_hint')}
        aria-label={t('epub_search')}
      />
      <p
        role="status"
        className="flex h-5 items-center gap-2 text-sm text-muted-foreground"
      >
        {busy && <Spinner className="size-4" />}
        {(found.length > 0 || (!busy && query.trim().length > 1)) &&
          t('epub_found', {
            count: found.length,
            shown: found.length >= MAX_FOUND ? `${MAX_FOUND}+` : found.length,
          })}
      </p>
      <ul className="space-y-1">
        {found.map((result, index) => (
          <li key={result.cfi}>
            {result.chapter !== found[index - 1]?.chapter && (
              <h3 className="pt-3 pb-1 text-xs font-medium text-muted-foreground">
                {result.chapter}
              </h3>
            )}
            <button
              type="button"
              className="w-full rounded px-2 py-1.5 text-left text-sm hover:bg-accent"
              onClick={() => onPick(result.cfi)}
            >
              {result.before}
              <mark className="rounded-sm bg-yellow-400/80 text-black">
                {result.match}
              </mark>
              {result.after}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
