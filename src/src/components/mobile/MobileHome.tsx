import * as React from 'react';
import {
  ArrowDownAZ,
  ArrowUpAZ,
  CheckSquare,
  FileUp,
  LibraryBig,
  Search,
  SlidersHorizontal,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import {
  Drawer,
  DrawerContent,
  DrawerDescription,
  DrawerFooter,
  DrawerHeader,
  DrawerTitle,
} from '@/components/ui/drawer.tsx';
import VirtualizedCardGrid from '@/components/collectionner/card/VirtualizedCardGrid.tsx';
import { useLibraryData } from '@/components/collectionner/home/useLibraryData.ts';
import {
  FilterPanel,
  activeFilterCount,
  applySearchFilterSort,
  defaultFilterState,
  type SearchFilterState,
  type SortField,
} from '@/components/collectionner/home/SearchFilterBar.tsx';
import {
  jellyfinRef,
  navFor,
  type JellyfinNav,
} from '@/API/jellyfinLibrary.ts';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { IS_WEB } from '@/lib/platform';
import { cn } from '@/lib/utils.ts';
import { buildLibraryIndex } from '@/components/collectionner/home/libraryIndex.ts';
import SmartFilters from '@/components/collectionner/home/SmartFilters.tsx';
import HomeShelves from '@/components/collectionner/home/HomeShelves.tsx';
import { useArrangement } from '@/components/collectionner/home/homeLayout.ts';
import type { HomePreset } from '@/components/collectionner/home/Home.tsx';
import BulkBar from '@/components/collectionner/bulk/BulkBar.tsx';
import { useSelection } from '@/components/collectionner/bulk/selection.ts';
import MobileCard from './MobileCard.tsx';
import { resumeBook, setReadingNow } from '@/lib/lastBook.ts';
import { updateHomeWidget } from '@/lib/homeWidget.ts';
import ContinueReadingRail from './ContinueReadingRail.tsx';
import * as SyncAPI from '@/API/SyncAPI';
import { DESKTOP_SOURCE_KEY, openDesktopBook } from '@/API/desktopStreaming';

type BookOrSeries = DisplayBook | DisplaySeries;
type Shelf = 'series' | 'books';

function DesktopCard({
  item,
  peerId,
  bookId,
  onOpen,
}: {
  item: BookOrSeries;
  peerId: string;
  bookId: string;
  onOpen: () => void;
}) {
  const [cover, setCover] = React.useState('');
  React.useEffect(() => {
    let active = true;
    SyncAPI.readRemotePage(peerId, bookId, 0)
      .then((src) => {
        if (active) setCover(src);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [peerId, bookId]);
  return <MobileCard item={{ ...item, cover_url: cover }} onOpen={onOpen} />;
}

const SORTS: { field: SortField; label: string }[] = [
  { field: 'name', label: 'sortByName' },
  { field: 'note', label: 'rating' },
  { field: 'date', label: 'dates' },
  { field: 'favorite', label: 'favorite' },
  { field: 'trending', label: 'trending' },
];

interface MobileHomeProps {
  handleOpenDetails: (open: boolean, book: BookOrSeries, provider: any) => void;
  handleOpenSeries: (
    open: boolean,
    series: BookOrSeries,
    provider: any
  ) => void;
  onOpenJellyfin: (nav: JellyfinNav) => void;
  onOpenLibraries: () => void;
  onImport: () => void;
  onOpenShelf: (id: string) => void;
  onChanged: () => void;
  preset?: HomePreset | null;
  CosmicComicsTemp: string;
  refreshKey?: number;
}

export default function MobileHome({
  handleOpenDetails,
  handleOpenSeries,
  onOpenJellyfin,
  onOpenLibraries,
  onImport,
  onOpenShelf,
  onChanged,
  preset,
  CosmicComicsTemp,
  refreshKey,
}: MobileHomeProps) {
  const { t } = useTranslation();
  const {
    books,
    series,
    reading,
    jellyfin,
    isLoading,
    expiredServers,
    bookTotal,
    hasMoreBooks,
    loadingMore,
    loadMore,
  } = useLibraryData(CosmicComicsTemp, refreshKey);
  const [filter, setFilter] = React.useState<SearchFilterState>(
    preset?.filter ?? defaultFilterState
  );
  const [shown, setShown] = React.useState(preset?.nonce);
  if (preset && preset.nonce !== shown) {
    setShown(preset.nonce);
    setFilter(preset.filter);
  }
  React.useEffect(() => {
    if (isLoading) return;
    setReadingNow(reading);
    updateHomeWidget(reading, t);
  }, [isLoading, reading, t]);
  const [picking, setPicking] = React.useState(false);
  const selection = useSelection(picking);
  const { layout } = useArrangement();
  const library = React.useMemo(
    () => ({ books, series, reading }),
    [books, series, reading]
  );
  const [shelf, setShelf] = React.useState<Shelf>('series');
  const [filterOpen, setFilterOpen] = React.useState(false);
  const [peers, setPeers] = React.useState<SyncAPI.SyncPeer[]>([]);
  const [source, setSource] = React.useState(
    () => sessionStorage.getItem(DESKTOP_SOURCE_KEY) ?? 'local'
  );
  const [remoteBooks, setRemoteBooks] = React.useState<SyncAPI.StreamBook[]>(
    []
  );
  const [remoteError, setRemoteError] = React.useState('');
  const [remoteLoading, setRemoteLoading] = React.useState(false);
  const [desktopSeries, setDesktopSeries] = React.useState<string | null>(() =>
    sessionStorage.getItem('desktop.streaming.series')
  );

  React.useEffect(() => {
    let active = true;
    const refresh = () =>
      SyncAPI.listPeers()
        .then((list) => {
          if (active)
            setPeers(
              list.filter(
                (p) => p.paired && !['android', 'ios'].includes(p.platform)
              )
            );
        })
        .catch(() => {});
    void SyncAPI.startSync()
      .then(refresh)
      .catch(() => {});
    const unlisten = SyncAPI.onPeersChanged(refresh);
    return () => {
      active = false;
      void unlisten.then((stop) => stop());
    };
  }, []);

  React.useEffect(() => {
    if (source === 'local') return;
    let active = true;
    setRemoteLoading(true);
    setRemoteError('');
    SyncAPI.startSync()
      .then(() => SyncAPI.browseRemoteBooks(source))
      .then((books) => {
        if (active) setRemoteBooks(books);
      })
      .catch((error) => {
        if (active) {
          setRemoteBooks([]);
          setRemoteError(String(error));
        }
      })
      .finally(() => {
        if (active) setRemoteLoading(false);
      });
    return () => {
      active = false;
    };
  }, [source]);

  React.useEffect(() => {
    document.body.style.background = 'var(--theme-gradient, var(--background))';
  }, []);

  const index = React.useMemo(
    () => buildLibraryIndex(books, series),
    [books, series]
  );
  const shownSeries = React.useMemo(
    () => applySearchFilterSort(series, filter, index),
    [series, filter, index]
  );
  const shownBooks = React.useMemo(
    () => applySearchFilterSort(books, filter, index),
    [books, filter, index]
  );

  const filtering = filter.query !== '' || activeFilterCount(filter) > 0;
  const shelves: { id: Shelf; label: string; count: number }[] = [
    { id: 'series', label: t('series'), count: shownSeries.length },
    {
      id: 'books',
      label: t('books'),
      count: filtering ? shownBooks.length : bookTotal,
    },
  ];
  const activeShelf = shelf;
  const items: BookOrSeries[] =
    activeShelf === 'series' ? shownSeries : shownBooks;

  const openBook = (item: BookOrSeries) => {
    const ref = jellyfinRef(item);
    if (ref) onOpenJellyfin(navFor(ref, item.title));
    else handleOpenDetails(true, item, item.provider_id);
  };
  const openItem = (item: BookOrSeries) =>
    'page_count' in item ? openBook(item) : openSeries(item);
  const openSeries = (item: BookOrSeries) => {
    const ref = jellyfinRef(item);
    if (ref) onOpenJellyfin(navFor(ref, item.title));
    else handleOpenSeries(true, item, item.provider_id);
  };
  const resume = (book: DisplayBook) => {
    const ref = jellyfinRef(book);
    if (ref) {
      onOpenJellyfin(navFor(ref, book.title));
      return;
    }
    resumeBook(book);
  };

  const empty = !isLoading && books.length === 0 && series.length === 0;

  const sourceSelector = (
    <select
      aria-label="Library source"
      value={source}
      onChange={(event) => {
        const value = event.target.value;
        setSource(value);
        setDesktopSeries(null);
        sessionStorage.removeItem('desktop.streaming.series');
        if (value === 'local') sessionStorage.removeItem(DESKTOP_SOURCE_KEY);
        else sessionStorage.setItem(DESKTOP_SOURCE_KEY, value);
      }}
      className="h-10 w-full rounded-lg border bg-background px-3 text-sm"
    >
      <option value="local">This device</option>
      {source !== 'local' && !peers.some((p) => p.id === source) && (
        <option value={source}>Desktop library</option>
      )}
      {peers.map((peer) => (
        <option key={peer.id} value={peer.id}>
          {peer.name}
        </option>
      ))}
    </select>
  );

  if (source !== 'local') {
    const peerName =
      peers.find((p) => p.id === source)?.name ?? 'Desktop library';
    const filtered = remoteBooks
      .filter((book) =>
        book.title.toLowerCase().includes(filter.query.toLowerCase())
      )
      .sort((a, b) =>
        a.title.localeCompare(b.title, undefined, { numeric: true })
      );
    const visibleBooks = desktopSeries
      ? filtered.filter((book) => book.series_id === desktopSeries)
      : filtered;
    const cards: DisplayBook[] = visibleBooks.map((book) => ({
      id: book.id,
      external_id: book.id,
      provider_id: 0,
      provider_name: peerName,
      title: book.title,
      path: '',
      cover_url: '',
      description: '',
      issue_number: '',
      format: '',
      page_count: book.page_count,
      creators: [],
      characters: [],
      read: false,
      reading: false,
      unread: true,
      favorite: false,
      note: null,
      lock: false,
      reading_progress: {
        last_page: book.last_page,
        page_count: book.page_count,
        percentage: book.page_count
          ? (book.last_page * 100) / book.page_count
          : 0,
      },
      extra: {},
      series_id: book.series_id,
    }));
    const groups = new Map<
      string,
      { title: string; books: SyncAPI.StreamBook[] }
    >();
    for (const book of filtered) {
      const id = book.series_id ?? `book:${book.id}`;
      const group = groups.get(id) ?? {
        title: book.series_title ?? book.title,
        books: [],
      };
      group.books.push(book);
      groups.set(id, group);
    }
    const seriesCards: DisplaySeries[] = [...groups].map(([id, group]) => ({
      id,
      external_id: id,
      provider_id: 0,
      provider_name: peerName,
      title: group.title,
      path: '',
      cover_url: '',
      bg_url: '',
      description: '',
      status: '',
      start_date: '',
      end_date: '',
      score: 0,
      genres: [],
      volumes: null,
      chapters: null,
      characters: [],
      staff: [],
      note: null,
      favorite: false,
      lock: false,
      book_count: group.books.length,
      read_count: 0,
      read_progress_text: '',
      extra: {},
    }));
    const items: BookOrSeries[] =
      !desktopSeries && shelf === 'series' ? seriesCards : cards;
    return (
      <div className="space-y-5">
        {sourceSelector}
        <input
          type="search"
          aria-label={t('searchInLibrary')}
          placeholder={t('searchInLibrary')}
          value={filter.query}
          onChange={(e) => setFilter({ ...filter, query: e.target.value })}
          className="h-11 w-full rounded-full border bg-muted/60 px-4 text-base"
        />
        {desktopSeries ? (
          <Button
            variant="outline"
            onClick={() => {
              setDesktopSeries(null);
              sessionStorage.removeItem('desktop.streaming.series');
            }}
          >
            Back to series
          </Button>
        ) : (
          <div
            role="tablist"
            className="flex gap-1 rounded-full bg-muted/70 p-1"
          >
            {(['series', 'books'] as const).map((id) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={shelf === id}
                onClick={() => setShelf(id)}
                className={cn(
                  'flex-1 rounded-full px-3 py-2 text-sm font-medium',
                  shelf === id && 'bg-background'
                )}
              >
                {t(id)}
              </button>
            ))}
          </div>
        )}
        {remoteLoading && (
          <div className="flex justify-center py-16">
            <Spinner />
          </div>
        )}
        {remoteError && (
          <div className="space-y-2 text-sm text-destructive">
            <p>{remoteError}</p>
            <Button
              variant="outline"
              onClick={() => {
                setRemoteLoading(true);
                setRemoteError('');
                SyncAPI.startSync()
                  .then(() => SyncAPI.browseRemoteBooks(source))
                  .then(setRemoteBooks)
                  .catch((e) => setRemoteError(String(e)))
                  .finally(() => setRemoteLoading(false));
              }}
            >
              Retry
            </Button>
          </div>
        )}
        {!remoteLoading &&
          !remoteError &&
          (items.length ? (
            <VirtualizedCardGrid
              items={items}
              handleOpenDetails={() => {}}
              rowEstimate={250}
              renderItem={(item) => {
                const book =
                  'page_count' in item
                    ? remoteBooks.find((b) => b.id === item.id)
                    : groups.get(item.id)?.books[0];
                if (!book) return null;
                return (
                  <DesktopCard
                    key={item.id}
                    item={item}
                    peerId={source}
                    bookId={book.id}
                    onOpen={() => {
                      if ('page_count' in item || item.id.startsWith('book:'))
                        openDesktopBook(source, peerName, book);
                      else {
                        setDesktopSeries(item.id);
                        sessionStorage.setItem(
                          'desktop.streaming.series',
                          item.id
                        );
                      }
                    }}
                  />
                );
              }}
            />
          ) : (
            <p className="py-10 text-center text-muted-foreground">
              {t('nothingHere')}
            </p>
          ))}
      </div>
    );
  }

  return (
    <div className="space-y-5">
      {peers.length > 0 && sourceSelector}
      <div className="flex items-center gap-2">
        <div className="relative min-w-0 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-3.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <input
            type="search"
            enterKeyHint="search"
            placeholder={t('searchInLibrary')}
            value={filter.query}
            onChange={(event) =>
              setFilter({ ...filter, query: event.target.value })
            }
            className="h-11 w-full rounded-full border border-border/70 bg-muted/60 pr-10 pl-10 text-base outline-none placeholder:text-muted-foreground focus:border-secondary [&::-webkit-search-cancel-button]:hidden"
          />
          {filter.query && (
            <button
              type="button"
              aria-label={t('reset')}
              onClick={() => setFilter({ ...filter, query: '' })}
              className="absolute top-1/2 right-2 flex size-8 -translate-y-1/2 items-center justify-center rounded-full text-muted-foreground active:bg-accent"
            >
              <X className="size-4" />
            </button>
          )}
        </div>
        <button
          type="button"
          aria-label={t('filters')}
          onClick={() => setFilterOpen(true)}
          className="relative flex size-11 shrink-0 items-center justify-center rounded-full border border-border/70 bg-muted/60 transition-colors active:bg-accent"
        >
          <SlidersHorizontal className="size-[18px]" />
          {activeFilterCount(filter) > 0 && (
            <span className="absolute -top-0.5 -right-0.5 flex size-[18px] items-center justify-center rounded-full bg-secondary text-[10px] font-bold text-secondary-foreground">
              {activeFilterCount(filter)}
            </span>
          )}
        </button>
      </div>

      <SmartFilters state={filter} onChange={setFilter} />

      {expiredServers.length > 0 && (
        <button
          type="button"
          onClick={onOpenLibraries}
          className="flex w-full items-center gap-3 rounded-2xl border border-destructive/40 bg-destructive/10 p-3 text-left text-sm"
        >
          <span className="flex-1">
            {t('jellyfin_expired_home', {
              name: expiredServers.map((s) => s.server.name).join(', '),
            })}
          </span>
          <LibraryBig className="size-4 shrink-0" />
        </button>
      )}

      {isLoading && (
        <div className="flex justify-center py-16">
          <Spinner className="size-7" />
        </div>
      )}

      {empty && (
        <div className="flex flex-col items-center gap-4 px-6 py-16 text-center">
          <div className="flex size-20 items-center justify-center rounded-full bg-muted">
            <LibraryBig className="size-9 text-muted-foreground" />
          </div>
          <p className="text-muted-foreground">
            {t('no-libraries-configured-yet')}
          </p>
          {!IS_WEB && (
            <Button onClick={onImport} className="rounded-full px-6">
              <FileUp className="size-4" />
              {t('open_file')}
            </Button>
          )}
        </div>
      )}

      {!isLoading && !empty && (
        <>
          {!filtering && !picking && (
            <>
              {layout.shelves.some((s) => s.kind === 'reading') && (
                <ContinueReadingRail
                  books={reading}
                  onOpen={openBook}
                  onResume={resume}
                />
              )}
              <HomeShelves
                library={library}
                index={index}
                onOpen={openItem}
                onOpenShelf={onOpenShelf}
                except="reading"
              />
            </>
          )}

          <div className="flex items-center gap-2">
            <div
              role="tablist"
              className="flex flex-1 gap-1 rounded-full bg-muted/70 p-1"
            >
              {shelves.map(({ id, label, count }) => (
                <button
                  key={id}
                  role="tab"
                  type="button"
                  aria-selected={activeShelf === id}
                  onClick={() => setShelf(id)}
                  className={cn(
                    'flex-1 rounded-full px-3 py-2 text-sm font-medium capitalize transition-colors',
                    activeShelf === id
                      ? 'bg-background text-foreground shadow'
                      : 'text-muted-foreground'
                  )}
                >
                  {label}
                  <span className="ml-1.5 text-xs opacity-60">
                    {count.toLocaleString()}
                  </span>
                </button>
              ))}
            </div>
            <button
              type="button"
              aria-pressed={picking}
              aria-label={t('bulk_select')}
              onClick={() => setPicking(!picking)}
              className={cn(
                'flex size-11 shrink-0 items-center justify-center rounded-full border border-border/70',
                picking
                  ? 'bg-secondary text-secondary-foreground'
                  : 'bg-muted/60'
              )}
            >
              <CheckSquare className="size-[18px]" />
            </button>
          </div>

          {items.length === 0 ? (
            <p className="py-10 text-center text-muted-foreground">
              {t('nothingHere')}
            </p>
          ) : (
            <VirtualizedCardGrid
              key={activeShelf}
              items={items}
              selection={selection}
              handleOpenDetails={() => {}}
              rowEstimate={250}
              renderItem={(item) => (
                <MobileCard
                  key={item.id}
                  item={item}
                  onOpen={() => openItem(item)}
                />
              )}
            />
          )}
          {activeShelf === 'books' && hasMoreBooks && (
            <div className="flex flex-col items-center gap-2 py-2 text-center text-sm text-muted-foreground">
              <span>
                {t('jellyfin_books_shown', {
                  shown: books.length.toLocaleString(),
                  total: bookTotal.toLocaleString(),
                })}
              </span>
              <Button
                variant="outline"
                className="rounded-full"
                onClick={loadMore}
                disabled={loadingMore}
              >
                {loadingMore && <Spinner />}
                {t('jellyfin_load_more')}
              </Button>
            </div>
          )}
        </>
      )}

      {selection && (
        <>
          <div className="h-24" />
          <BulkBar
            selection={selection}
            shown={items}
            onDone={() => setPicking(false)}
            onChanged={onChanged}
          />
        </>
      )}

      <Drawer open={filterOpen} onOpenChange={setFilterOpen}>
        <DrawerContent className="rounded-t-3xl">
          <DrawerHeader className="text-left">
            <DrawerTitle>{t('filters')}</DrawerTitle>
            <DrawerDescription className="sr-only">
              {t('sortBy')}
            </DrawerDescription>
          </DrawerHeader>
          <div className="space-y-6 overflow-y-auto px-4 pb-2">
            <div className="space-y-2">
              <p className="text-xs font-medium text-muted-foreground">
                {t('sortBy')}
              </p>
              <div className="flex flex-wrap gap-2">
                {SORTS.map(({ field, label }) => (
                  <button
                    key={field}
                    type="button"
                    onClick={() => setFilter({ ...filter, sort: field })}
                    className={cn(
                      'rounded-full border px-4 py-2 text-sm transition-colors',
                      filter.sort === field
                        ? 'border-secondary bg-secondary text-secondary-foreground'
                        : 'border-border bg-muted/50'
                    )}
                  >
                    {t(label)}
                  </button>
                ))}
                <button
                  type="button"
                  aria-label={
                    filter.order === 'asc' ? t('ascending') : t('descending')
                  }
                  onClick={() =>
                    setFilter({
                      ...filter,
                      order: filter.order === 'asc' ? 'desc' : 'asc',
                    })
                  }
                  className="flex items-center gap-1.5 rounded-full border border-border bg-muted/50 px-4 py-2 text-sm"
                >
                  {filter.order === 'asc' ? (
                    <ArrowDownAZ className="size-4" />
                  ) : (
                    <ArrowUpAZ className="size-4" />
                  )}
                  {filter.order === 'asc' ? t('ascending') : t('descending')}
                </button>
              </div>
            </div>
            <FilterPanel
              state={filter}
              onChange={setFilter}
              jellyfinSources={jellyfin?.sources}
              genres={index.genres}
            />
          </div>
          <DrawerFooter className="flex-row gap-3 pb-[max(1.25rem,env(safe-area-inset-bottom))]">
            <Button
              variant="outline"
              className="flex-1 rounded-full"
              onClick={() => setFilter({ ...defaultFilterState })}
            >
              {t('reset')}
            </Button>
            <Button
              className="flex-1 rounded-full"
              onClick={() => setFilterOpen(false)}
            >
              {t('close')}
            </Button>
          </DrawerFooter>
        </DrawerContent>
      </Drawer>
    </div>
  );
}
