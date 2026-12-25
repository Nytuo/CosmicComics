import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { ScanText, Search, Square } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { NativeSelect } from '@/components/ui/native-select.tsx';
import { Progress } from '@/components/ui/progress.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as TauriAPI from '@/API/TauriAPI';
import * as TextAPI from '@/API/TextAPI';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { canEdit } from '@/lib/backend';
import {
  isPictures,
  onReadingState,
  readingState,
  readLibrary,
  stopLibrary,
} from '@/lib/ocr/libraryReader.ts';
import {
  OCR_LANGUAGES,
  languageName,
  saveLanguage,
  savedLanguage,
} from '@/lib/ocr/readPage.ts';
import { resolveImageUrl } from '@/utils/imageUrl.ts';

function openAt(book: DisplayBook, page: number) {
  localStorage.setItem('currentBook', book.path);
  localStorage.setItem('currentPage', String(page));
  window.location.href = '/viewer';
}

/** Finds the page where something was said, in every book already read. */
export default function TextSearchPage() {
  const { t, i18n } = useTranslation();
  const [query, setQuery] = React.useState('');
  const [found, setFound] = React.useState<TextAPI.TextMatch[] | null>(null);
  const [searching, setSearching] = React.useState(false);
  const [books, setBooks] = React.useState<DisplayBook[]>([]);
  const [allSeries, setAllSeries] = React.useState<DisplaySeries[]>([]);
  const [read, setRead] = React.useState<Map<string, number>>(new Map());
  const [lang, setLang] = React.useState(savedLanguage);
  const [series, setSeries] = React.useState('');
  const job = React.useSyncExternalStore(onReadingState, readingState);

  React.useEffect(() => {
    Promise.all([TauriAPI.getAllBooks(), TauriAPI.getAllSeries()])
      .then(([books, series]) => {
        setBooks(books);
        setAllSeries(
          series
            .filter((s) => canEdit(s.id))
            .sort((a, b) => a.title.localeCompare(b.title))
        );
      })
      .catch((e) => ToasterHandler(String(e), 'error'));
  }, []);
  // Counted again when the job starts or stops.
  React.useEffect(() => {
    TextAPI.getTextCoverage()
      .then((all) =>
        setRead(new Map(all.map((c) => [c.book_id, c.pages.length])))
      )
      .catch(() => {});
  }, [job.running]);

  const byId = React.useMemo(
    () => new Map(books.map((b) => [b.id, b])),
    [books]
  );
  const readable = React.useMemo(
    () => books.filter((b) => isPictures(b) && canEdit(b.id)),
    [books]
  );
  const picked = series
    ? readable.filter((b) => b.series_id === series)
    : readable;
  const left = picked.filter(
    (b) => !b.page_count || (read.get(b.id) ?? 0) < b.page_count
  );

  const search = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!query.trim()) return;
    setSearching(true);
    try {
      setFound(await TextAPI.searchText(query));
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setSearching(false);
    }
  };
  const start = () =>
    readLibrary(left, lang).catch((e) => ToasterHandler(String(e), 'error'));

  return (
    <div className="mx-auto w-full max-w-4xl space-y-6">
      <div>
        <h1 className="text-2xl font-semibold max-md:sr-only">
          {t('dialogue_search')}
        </h1>
        <p className="text-sm text-muted-foreground">{t('dialogue_hint')}</p>
      </div>

      <form onSubmit={search} className="flex gap-2">
        <Input
          type="search"
          aria-label={t('dialogue_search')}
          placeholder={t('dialogue_placeholder')}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <Button type="submit" disabled={searching || !query.trim()}>
          {searching ? (
            <Spinner className="size-4" />
          ) : (
            <Search className="size-4" />
          )}
          {t('search')}
        </Button>
      </form>

      {found && found.length === 0 && (
        <p className="py-6 text-center text-muted-foreground">
          {t(read.size > 0 ? 'dialogue_none' : 'dialogue_nothing_read')}
        </p>
      )}
      {found && found.length > 0 && (
        <ul className="divide-y rounded-lg border">
          {found.map((match, i) => {
            const book = byId.get(match.book_id);
            if (!book) return null;
            return (
              <li key={i}>
                <button
                  type="button"
                  onClick={() => openAt(book, match.page)}
                  className="flex w-full items-center gap-3 p-3 text-left hover:bg-muted/60"
                >
                  <img
                    src={resolveImageUrl(book.cover_url)}
                    alt=""
                    loading="lazy"
                    className="h-16 w-11 shrink-0 rounded object-cover"
                  />
                  <span className="min-w-0">
                    <span className="line-clamp-2">
                      {match.block.text.replace(/\s+/g, ' ')}
                    </span>
                    <span className="block truncate text-xs text-muted-foreground">
                      {book.title} · {t('page')} {match.page + 1}
                    </span>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}

      {readable.length > 0 && (
        <section className="space-y-4 rounded-lg border p-4">
          <div>
            <h2 className="flex items-center gap-2 font-semibold">
              <ScanText className="size-4" />
              {t('dialogue_read_books')}
            </h2>
            <p className="text-sm text-muted-foreground">
              {t('dialogue_read_hint')}
            </p>
          </div>
          {job.running ? (
            <div className="space-y-2">
              <Progress
                value={
                  ((job.done + job.page / Math.max(1, job.pages)) * 100) /
                  Math.max(1, job.total)
                }
              />
              <div className="flex items-center gap-3">
                <p className="min-w-0 flex-1 truncate text-sm">
                  {job.done + 1} / {job.total} · {job.title}
                  {job.pages > 0 && ` · ${job.page + 1}/${job.pages}`}
                </p>
                <Button size="sm" variant="outline" onClick={stopLibrary}>
                  <Square className="size-4" />
                  {t('dialogue_stop')}
                </Button>
              </div>
            </div>
          ) : (
            <>
              <div className="grid gap-3 sm:grid-cols-2">
                <div className="space-y-1">
                  <Label htmlFor="text-lang">{t('page_text_language')}</Label>
                  <NativeSelect
                    id="text-lang"
                    value={lang}
                    onChange={(e) => {
                      saveLanguage(e.target.value);
                      setLang(e.target.value);
                    }}
                  >
                    {OCR_LANGUAGES.map((l) => (
                      <option key={l.id} value={l.id}>
                        {languageName(l.code, i18n.language)}
                      </option>
                    ))}
                  </NativeSelect>
                </div>
                <div className="space-y-1">
                  <Label htmlFor="text-series">{t('dialogue_which')}</Label>
                  <NativeSelect
                    id="text-series"
                    value={series}
                    onChange={(e) => setSeries(e.target.value)}
                  >
                    <option value="">{t('dialogue_everything')}</option>
                    {allSeries.map((s) => (
                      <option key={s.id} value={s.id}>
                        {s.title}
                      </option>
                    ))}
                  </NativeSelect>
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-3">
                <Button onClick={start} disabled={left.length === 0}>
                  {t('dialogue_start')}
                </Button>
                <p className="text-sm text-muted-foreground">
                  {t('dialogue_done', {
                    done: picked.length - left.length,
                    total: picked.length,
                  })}
                  {job.failed > 0 &&
                    ` · ${t('dialogue_failed', { count: job.failed })}`}
                </p>
              </div>
            </>
          )}
        </section>
      )}
    </div>
  );
}
