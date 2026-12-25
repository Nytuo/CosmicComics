import * as React from 'react';
import { useTranslation } from 'react-i18next';
import {
  ArrowLeft,
  BookOpen,
  CheckCircle2,
  Folder,
  Search,
  Trash2,
} from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Progress } from '@/components/ui/progress.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as OpdsAPI from '@/API/OpdsAPI';
import type { OpdsCatalog, OpdsEntry, OpdsFeed } from '@/API/OpdsAPI';
import { lastPageOf } from '@/utils/filePositions.ts';

export const OPDS_NAV_KEY = 'opds.nav';

interface Step {
  link: string | null;
  query?: string;
}

export interface OpdsNav {
  catalog: OpdsCatalog;
  steps: Step[];
}

/** The page the reader comes back to after a book. */
export function savedOpdsNav(): OpdsNav | null {
  if (localStorage.getItem('collectionnerView') !== 'opds') return null;
  try {
    return JSON.parse(sessionStorage.getItem(OPDS_NAV_KEY) ?? 'null');
  } catch {
    return null;
  }
}

const plain = (html: string) =>
  new DOMParser().parseFromString(html, 'text/html').body.textContent ?? '';

export default function OpdsBrowser({
  nav,
  onExit,
}: {
  nav: OpdsNav;
  onExit: () => void;
}) {
  const { t } = useTranslation();
  const { catalog } = nav;
  const [steps, setSteps] = React.useState<Step[]>(nav.steps);
  const [feed, setFeed] = React.useState<OpdsFeed | null>(null);
  const [search, setSearch] = React.useState('');
  const [searchLink, setSearchLink] = React.useState<string | null>(null);
  const [error, setError] = React.useState<string | null>(null);
  const [loading, setLoading] = React.useState(true);
  const [selected, setSelected] = React.useState<OpdsEntry | null>(null);
  const step = steps[steps.length - 1];

  React.useEffect(() => {
    sessionStorage.setItem(OPDS_NAV_KEY, JSON.stringify({ catalog, steps }));
  }, [catalog, steps]);

  React.useEffect(() => {
    let alive = true;
    setLoading(true);
    setError(null);
    setFeed(null);
    OpdsAPI.browse(catalog.id, step.link, step.query)
      .then(
        (next) => {
          if (!alive) return;
          setFeed(next);
          setSearchLink((known) => next.search ?? known);
        },
        (e) => alive && setError(String(e))
      )
      .finally(() => alive && setLoading(false));
    return () => {
      alive = false;
    };
  }, [catalog.id, step]);

  const more = async () => {
    if (!feed?.next) return;
    setLoading(true);
    try {
      const next = await OpdsAPI.browse(catalog.id, feed.next);
      setFeed({
        ...feed,
        entries: [...feed.entries, ...next.entries],
        next: next.next,
      });
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setLoading(false);
    }
  };

  const go = (next: Step) => {
    setSteps((all) => [...all, next]);
    window.scrollTo({ top: 0 });
  };

  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    if (searchLink && search.trim()) {
      go({ link: searchLink, query: search.trim() });
    }
  };

  const forget = async (entry: OpdsEntry) => {
    try {
      await OpdsAPI.forget(catalog.id, entry.file!);
      const update = (e: OpdsEntry) =>
        e.file === entry.file ? { ...e, path: null } : e;
      setFeed((f) => f && { ...f, entries: f.entries.map(update) });
      setSelected((s) => s && update(s));
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  };

  return (
    <div className="mx-auto w-full max-w-6xl space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="outline"
          size="sm"
          onClick={() =>
            steps.length > 1 ? setSteps(steps.slice(0, -1)) : onExit()
          }
        >
          <ArrowLeft className="mr-1 h-4 w-4" />
          {t('back')}
        </Button>
        <h1 className="min-w-0 flex-1 truncate text-lg font-semibold">
          {(steps.length > 1 && feed?.title) || catalog.name}
        </h1>
        {searchLink && (
          <form onSubmit={submit} className="relative w-full sm:w-64">
            <Search className="absolute left-2.5 top-2.5 h-4 w-4 text-muted-foreground" />
            <Input
              type="search"
              className="pl-8"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t('jellyfin_search_placeholder')}
              aria-label={t('jellyfin_search_placeholder')}
            />
          </form>
        )}
      </div>

      {error && <p className="text-sm text-destructive">{error}</p>}
      {feed && feed.entries.length === 0 && (
        <p className="py-10 text-center text-muted-foreground">
          {t('opds_empty')}
        </p>
      )}
      <div className="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-3 empty:hidden">
        {feed?.entries.map((entry, index) => (
          <button
            key={`${entry.file ?? entry.feed}:${index}`}
            type="button"
            className="group min-w-0 text-left"
            onClick={() =>
              entry.feed ? go({ link: entry.feed }) : setSelected(entry)
            }
          >
            <span className="relative flex aspect-2/3 items-center justify-center overflow-hidden rounded-xl bg-muted ring-1 ring-border/60 transition-transform group-active:scale-[0.97]">
              {entry.image ? (
                <img
                  src={OpdsAPI.imageUrl(catalog.id, entry.image)}
                  alt=""
                  loading="lazy"
                  className="size-full object-cover"
                />
              ) : entry.feed ? (
                <Folder className="size-10 text-muted-foreground" />
              ) : (
                <BookOpen className="size-10 text-muted-foreground" />
              )}
              {entry.path && catalog.kind !== 'folder' && (
                <CheckCircle2 className="absolute right-1.5 bottom-1.5 size-5 text-green-400 drop-shadow" />
              )}
            </span>
            <span className="mt-2 line-clamp-2 text-sm font-medium">
              {entry.title}
            </span>
          </button>
        ))}
      </div>
      {loading && (
        <div className="flex justify-center p-6">
          <Spinner className="size-6" />
        </div>
      )}
      {feed?.next && !loading && (
        <div className="flex justify-center">
          <Button variant="outline" onClick={more}>
            {t('jellyfin_load_more')}
          </Button>
        </div>
      )}
      {selected && (
        <OpdsBook
          catalog={catalog}
          entry={selected}
          onClose={() => setSelected(null)}
          onForget={() => forget(selected)}
        />
      )}
    </div>
  );
}

function OpdsBook({
  catalog,
  entry,
  onClose,
  onForget,
}: {
  catalog: OpdsCatalog;
  entry: OpdsEntry;
  onClose: () => void;
  onForget: () => void;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = React.useState(false);
  const [percent, setPercent] = React.useState<number | null>(null);

  const read = async () => {
    setBusy(true);
    try {
      const path =
        entry.path ?? (await OpdsAPI.download(catalog.id, entry, setPercent));
      localStorage.setItem('currentBook', path);
      localStorage.removeItem('currentFraction');
      const page = lastPageOf(path);
      if (page > 0) localStorage.setItem('currentPage', String(page));
      else localStorage.removeItem('currentPage');
      localStorage.setItem('collectionnerView', 'opds');
      window.location.href = '/viewer';
    } catch (e) {
      ToasterHandler(String(e), 'error');
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <DialogContent className="max-h-[90svh] overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{entry.title}</DialogTitle>
          <DialogDescription>
            {[entry.authors.join(', '), entry.format?.toUpperCase()]
              .filter(Boolean)
              .join(' · ')}
          </DialogDescription>
        </DialogHeader>
        <div className="flex gap-4">
          {entry.image && (
            <img
              src={OpdsAPI.imageUrl(catalog.id, entry.image)}
              alt=""
              className="h-44 w-auto shrink-0 self-start rounded-lg"
            />
          )}
          <p className="text-sm whitespace-pre-line text-muted-foreground">
            {plain(entry.summary)}
          </p>
        </div>
        {busy && <Progress value={percent ?? 0} />}
        <div className="flex flex-wrap justify-end gap-2">
          {entry.path && catalog.kind !== 'folder' && (
            <Button variant="outline" disabled={busy} onClick={onForget}>
              <Trash2 className="h-4 w-4" />
              {t('opds_forget')}
            </Button>
          )}
          <Button disabled={busy} onClick={read}>
            {busy ? <Spinner /> : <BookOpen className="h-4 w-4" />}
            {t(entry.path ? 'opds_read' : 'opds_download_read')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
