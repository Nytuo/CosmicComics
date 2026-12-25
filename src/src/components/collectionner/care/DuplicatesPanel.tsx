import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Copy, Images, Search, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Checkbox } from '@/components/ui/checkbox.tsx';
import { Progress } from '@/components/ui/progress.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as TauriAPI from '@/API/TauriAPI';
import type {
  CareApi,
  Cleaned,
  DuplicateGroup,
  Duplicates,
} from '@/API/CareAPI';
import type { DisplayBook } from '@/interfaces/IDisplayBook.ts';
import { cn } from '@/lib/utils.ts';
import { resolveImageUrl } from '@/utils/imageUrl.ts';
import { formatBytes } from '../stats/format.ts';
import Confirm from './Confirm.tsx';

const POLL_MS = 700;

const progressOf = (book?: DisplayBook) =>
  book ? (book.read ? 100 : (book.reading_progress?.percentage ?? 0)) : 0;

/** Finds what the library has twice, and removes what the user chooses. */
export default function DuplicatesPanel({ api }: { api: CareApi }) {
  const { t } = useTranslation();
  const [found, setFound] = React.useState<Duplicates | null>(null);
  const [books, setBooks] = React.useState<Map<string, DisplayBook>>(new Map());
  const [pages, setPages] = React.useState<ReadonlySet<string>>(new Set());
  const [asking, setAsking] = React.useState(false);
  const running = found?.running ?? false;

  const refresh = React.useCallback(async () => {
    try {
      setFound(await api.duplicates());
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  }, [api]);

  React.useEffect(() => {
    refresh();
    TauriAPI.getAllBooks().then(
      (all) => setBooks(new Map(all.map((b) => [b.id, b]))),
      () => {}
    );
  }, [refresh]);

  React.useEffect(() => {
    if (!running) return;
    const timer = window.setInterval(refresh, POLL_MS);
    return () => window.clearInterval(timer);
  }, [running, refresh]);

  const search = async () => {
    try {
      await api.findDuplicates();
      setPages(new Set());
      await refresh();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  };

  const clean = async (work: () => Promise<Cleaned>) => {
    try {
      const { changed, errors } = await work();
      if (changed) {
        ToasterHandler(t('duplicates_cleaned', { count: changed }), 'success');
      }
      if (errors.length) ToasterHandler(errors.slice(0, 3).join('\n'), 'error');
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
    await refresh();
  };

  const togglePage = (key: string) =>
    setPages((now) => {
      const next = new Set(now);
      if (!next.delete(key)) next.add(key);
      return next;
    });

  const nothing =
    found?.searched_at && !found.groups.length && !found.pages.length;

  return (
    <section className="space-y-4">
      <div className="space-y-1">
        <h3 className="text-base font-semibold">{t('duplicates_title')}</h3>
        <p className="text-sm text-muted-foreground">{t('duplicates_hint')}</p>
      </div>
      {running ? (
        <Progress
          aria-label={t('duplicates_searching')}
          value={(found!.done * 100) / Math.max(1, found!.total)}
        />
      ) : (
        <Button size="sm" variant="outline" onClick={search}>
          <Search className="size-4" />
          {t('duplicates_search')}
        </Button>
      )}
      {nothing && (
        <p className="text-sm text-muted-foreground">{t('duplicates_none')}</p>
      )}

      {found?.groups.map((group) => (
        <Group
          key={group.books.map((b) => b.id).join()}
          group={group}
          books={books}
          onRemove={(keep, remove) =>
            clean(() => api.removeDuplicates(keep, remove))
          }
        />
      ))}

      {!!found?.pages.length && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-2">
            <h4 className="mr-auto flex items-center gap-2 text-sm font-medium">
              <Images className="size-4" />
              {t('duplicates_pages')}
            </h4>
            <Button
              size="sm"
              variant="destructive"
              disabled={pages.size === 0}
              onClick={() => setAsking(true)}
            >
              <Trash2 className="size-4" />
              {t('duplicates_remove_pages', { count: pages.size })}
            </Button>
          </div>
          <p className="text-xs text-muted-foreground">
            {t('duplicates_pages_hint')}
          </p>
          <ul className="grid grid-cols-3 gap-3 sm:grid-cols-5">
            {found.pages.map((page) => {
              const count = new Set(page.places.map((p) => p.id)).size;
              const titles = page.places
                .slice(0, 5)
                .map((p) => `${books.get(p.id)?.title ?? p.id} (${p.page + 1})`)
                .join('\n');
              const chosen = pages.has(page.key);
              return (
                <li key={page.key}>
                  <label title={titles} className="block cursor-pointer">
                    <span
                      className={cn(
                        'relative block overflow-hidden rounded-lg ring-1 ring-border',
                        chosen && 'ring-4 ring-destructive'
                      )}
                    >
                      <img
                        src={page.preview}
                        alt=""
                        className="aspect-2/3 w-full bg-muted object-contain"
                      />
                      <Checkbox
                        className="absolute top-2 right-2 bg-background"
                        aria-label={titles}
                        checked={chosen}
                        onCheckedChange={() => togglePage(page.key)}
                      />
                    </span>
                    <span className="mt-1 block text-center text-xs text-muted-foreground">
                      {t('duplicates_in_books', { count })}
                    </span>
                  </label>
                </li>
              );
            })}
          </ul>
        </div>
      )}
      {asking && (
        <Confirm
          title={t('duplicates_remove_pages', { count: pages.size })}
          description={t('duplicates_pages_confirm')}
          action={t('duplicates_remove')}
          onClose={() => setAsking(false)}
          onConfirm={() => {
            setAsking(false);
            clean(() => api.removePages([...pages]));
            setPages(new Set());
          }}
        />
      )}
    </section>
  );
}

function Group({
  group,
  books,
  onRemove,
}: {
  group: DuplicateGroup;
  books: Map<string, DisplayBook>;
  onRemove: (keep: string, remove: string[]) => void;
}) {
  const { t } = useTranslation();
  const id = React.useId();
  const [chosen, setChosen] = React.useState('');
  const [asking, setAsking] = React.useState(false);
  // The one that was read most, then the best scan.
  const best = [...group.books].sort(
    (a, b) =>
      progressOf(books.get(b.id)) - progressOf(books.get(a.id)) ||
      b.size - a.size
  )[0];
  const keep = chosen || best.id;
  const others = group.books.filter((b) => b.id !== keep);

  return (
    <fieldset className="rounded-xl border p-3">
      <legend className="flex items-center gap-1.5 px-1 text-xs text-muted-foreground">
        <Copy className="size-3.5" />
        {t(group.identical ? 'duplicates_same_file' : 'duplicates_same_issue')}
      </legend>
      <ul className="space-y-2">
        {group.books.map((copy) => {
          const book = books.get(copy.id);
          const read = Math.round(progressOf(book));
          return (
            <li key={copy.id}>
              <label className="flex cursor-pointer items-center gap-3 text-sm">
                <input
                  type="radio"
                  name={id}
                  checked={copy.id === keep}
                  onChange={() => setChosen(copy.id)}
                />
                <img
                  src={resolveImageUrl(book?.cover_url ?? '')}
                  alt=""
                  loading="lazy"
                  className="h-14 w-10 shrink-0 rounded bg-muted object-cover"
                />
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium">
                    {book?.title ?? copy.id}
                  </span>
                  <span className="block text-xs break-all text-muted-foreground">
                    {copy.file}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {formatBytes(copy.size)}
                    {!!book?.page_count &&
                      ` · ${t('duplicates_page_count', { count: book.page_count })}`}
                    {read > 0 &&
                      ` · ${t('duplicates_read', { percent: read })}`}
                  </span>
                </span>
                <span
                  className={cn(
                    'text-xs',
                    copy.id === keep
                      ? 'text-green-500'
                      : 'text-muted-foreground'
                  )}
                >
                  {t(copy.id === keep ? 'duplicates_kept' : 'duplicates_goes')}
                </span>
              </label>
            </li>
          );
        })}
      </ul>
      <Button
        size="sm"
        variant="outline"
        className="mt-3"
        onClick={() => setAsking(true)}
      >
        <Trash2 className="size-4" />
        {t('duplicates_remove_others')}
      </Button>
      {asking && (
        <Confirm
          title={t('duplicates_remove_others')}
          description={t('duplicates_files_confirm')}
          action={t('duplicates_remove')}
          onClose={() => setAsking(false)}
          onConfirm={() => {
            setAsking(false);
            onRemove(
              keep,
              others.map((b) => b.id)
            );
          }}
        >
          <ul className="max-h-40 space-y-1 overflow-y-auto text-xs break-all">
            {others.map((b) => (
              <li key={b.id}>{b.file}</li>
            ))}
          </ul>
        </Confirm>
      )}
    </fieldset>
  );
}
