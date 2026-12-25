import { canEdit } from '@/lib/backend';
import { IS_WEB } from '@/lib/platform';
import VirtualizedCardGrid from '@/components/collectionner/card/VirtualizedCardGrid.tsx';
import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '@/components/ui/tabs.tsx';
import { Button } from '@/components/ui/button.tsx';
import { CheckSquare, Plus } from 'lucide-react';
import { Spinner } from '@/components/ui/spinner.tsx';
import {
  jellyfinRef,
  navFor,
  type JellyfinNav,
} from '@/API/jellyfinLibrary.ts';
import { useLibraryData } from '@/components/collectionner/home/useLibraryData.ts';
import SearchFilterBar, {
  applySearchFilterSort,
  defaultFilterState,
  type SearchFilterState,
} from '@/components/collectionner/home/SearchFilterBar.tsx';
import { buildLibraryIndex } from './libraryIndex.ts';
import SmartFilters from './SmartFilters.tsx';
import HomeShelves from './HomeShelves.tsx';
import { useArrangement } from './homeLayout.ts';
import BulkBar from '../bulk/BulkBar.tsx';
import { useSelection } from '../bulk/selection.ts';

/** A saved filter to show at once. The number makes it new each time. */
export interface HomePreset {
  filter: SearchFilterState;
  nonce: number;
}

function Home({
  handleOpenDetails,
  handleOpenSeries,
  onOpenAPISelector,
  CosmicComicsTemp,
  refreshKey,
  onOpenJellyfin,
  onOpenLibraries,
  onOpenShelf,
  onChanged,
  preset,
}: {
  handleOpenDetails: any;
  handleOpenSeries: any;
  onOpenAPISelector: () => void;
  CosmicComicsTemp: string;
  refreshKey?: number;
  onOpenJellyfin: (nav: JellyfinNav) => void;
  onOpenLibraries: () => void;
  onOpenShelf: (id: string) => void;
  onChanged: () => void;
  preset?: HomePreset | null;
}) {
  const { t } = useTranslation();
  const {
    books: mergedBooks,
    series: mergedSeries,
    reading: mergedReading,
    downloads: downloadBooks,
    jellyfin,
    isLoading,
    expiredServers,
    bookTotal,
    hasMoreBooks,
    loadingMore,
    loadMore,
  } = useLibraryData(CosmicComicsTemp, refreshKey);
  const formatCount = (n: number) => n.toLocaleString();
  const [filterState, setFilterState] = useState<SearchFilterState>(
    preset?.filter ?? defaultFilterState
  );
  const [activeTab, setActiveTab] = useState(preset ? 'all' : 'reading');
  const [shown, setShown] = useState(preset?.nonce);
  if (preset && preset.nonce !== shown) {
    setShown(preset.nonce);
    setFilterState(preset.filter);
    setActiveTab('all');
  }
  const [picking, setPicking] = useState(false);
  const selection = useSelection(picking);
  const { layout } = useArrangement();
  // On its own, what one is reading takes the whole page.
  const plain =
    layout.shelves.length === 1 && layout.shelves[0].kind === 'reading';
  const [activeAllSubTab, setActiveAllSubTab] = useState('series');

  const index = useMemo(
    () => buildLibraryIndex(mergedBooks, mergedSeries),
    [mergedBooks, mergedSeries]
  );
  const filteredReadingBooks = useMemo(
    () => applySearchFilterSort(mergedReading, filterState, index),
    [mergedReading, filterState, index]
  );
  const library = useMemo(
    () => ({
      books: mergedBooks,
      series: mergedSeries,
      reading: filteredReadingBooks,
    }),
    [mergedBooks, mergedSeries, filteredReadingBooks]
  );
  const filteredBooks = useMemo(
    () => applySearchFilterSort(mergedBooks, filterState, index),
    [mergedBooks, filterState, index]
  );
  const filteredSeries = useMemo(
    () => applySearchFilterSort(mergedSeries, filterState, index),
    [mergedSeries, filterState, index]
  );
  const filteredDownloadBooks = useMemo(
    () => applySearchFilterSort(downloadBooks, filterState, index),
    [downloadBooks, filterState, index]
  );

  const activeCounts = useMemo(() => {
    if (activeTab === 'reading') {
      return {
        total: mergedReading.length,
        filtered: filteredReadingBooks.length,
      };
    }
    if (activeTab === 'downloads') {
      return {
        total: downloadBooks.length,
        filtered: filteredDownloadBooks.length,
      };
    }
    if (activeAllSubTab === 'books') {
      return { total: bookTotal, filtered: filteredBooks.length };
    }
    return { total: mergedSeries.length, filtered: filteredSeries.length };
  }, [
    activeTab,
    activeAllSubTab,
    mergedReading.length,
    filteredReadingBooks.length,
    downloadBooks.length,
    filteredDownloadBooks.length,
    bookTotal,
    filteredBooks.length,
    mergedSeries.length,
    filteredSeries.length,
  ]);

  useEffect(() => {
    document.getElementsByTagName('body')[0].style.background =
      'var(--theme-gradient, var(--background))';
  }, []);

  const openBook = (isBook: boolean, item: any, id: any) => {
    const ref = jellyfinRef(item);
    if (ref) onOpenJellyfin(navFor(ref, item.title));
    else handleOpenDetails(isBook, item, id);
  };
  const openSeries = (_isBook: boolean, item: any) => {
    const ref = jellyfinRef(item);
    if (ref) onOpenJellyfin(navFor(ref, item.title));
    else handleOpenSeries(true, item, item.provider_id);
  };

  return (
    <div id="home">
      <Tabs value={activeTab} onValueChange={setActiveTab}>
        <div className="flex flex-wrap items-center justify-between gap-2 mb-4">
          <TabsList>
            <TabsTrigger value="reading">{t('continue_reading')}</TabsTrigger>
            <TabsTrigger value="all">{t('ALL')}</TabsTrigger>
            {!IS_WEB && (
              <TabsTrigger value="downloads">{t('download')}</TabsTrigger>
            )}
          </TabsList>
          <span className="ml-auto" />
          <Button
            size="sm"
            variant={picking ? 'secondary' : 'outline'}
            aria-pressed={picking}
            onClick={() => setPicking(!picking)}
          >
            <CheckSquare className="h-4 w-4 sm:mr-1" />
            <span className="max-sm:sr-only">{t('bulk_select')}</span>
          </Button>
          {canEdit(null) && (
            <Button size="sm" variant="outline" onClick={onOpenAPISelector}>
              <Plus className="h-4 w-4 sm:mr-1" />
              <span className="hidden sm:inline">
                {t('add_a_new_manual_book')}
              </span>
              <span className="sr-only sm:hidden">
                {t('add_a_new_manual_book')}
              </span>
            </Button>
          )}
        </div>

        <SearchFilterBar
          state={filterState}
          onChange={setFilterState}
          totalCount={activeCounts.total}
          filteredCount={activeCounts.filtered}
          jellyfinSources={jellyfin?.sources}
          genres={index.genres}
        />
        <SmartFilters state={filterState} onChange={setFilterState} />

        {expiredServers.length > 0 && (
          <div className="mb-4 flex flex-wrap items-center gap-3 rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm">
            <span className="flex-1">
              {t('jellyfin_expired_home', {
                name: expiredServers.map((s) => s.server.name).join(', '),
              })}
            </span>
            <Button size="sm" variant="outline" onClick={onOpenLibraries}>
              {t('libraries')}
            </Button>
          </div>
        )}

        <TabsContent value="all">
          <div className="p-3">
            {isLoading ? (
              <div className="flex justify-center py-16">
                <Spinner className="size-8" />
              </div>
            ) : (
              <Tabs value={activeAllSubTab} onValueChange={setActiveAllSubTab}>
                <TabsList>
                  <TabsTrigger value="series">
                    {t('series')}
                    <span className="ml-1.5 text-xs opacity-60">
                      {formatCount(mergedSeries.length)}
                    </span>
                  </TabsTrigger>
                  <TabsTrigger value="books">
                    {t('books')}
                    <span className="ml-1.5 text-xs opacity-60">
                      {formatCount(bookTotal)}
                    </span>
                  </TabsTrigger>
                </TabsList>

                <TabsContent value="series">
                  {filteredSeries.length === 0 ? (
                    <p className="text-muted-foreground py-4">
                      {t('nothingHere')}
                    </p>
                  ) : (
                    <VirtualizedCardGrid
                      items={filteredSeries}
                      selection={selection}
                      handleOpenDetails={openSeries}
                    />
                  )}
                </TabsContent>

                <TabsContent value="books">
                  {filteredBooks.length === 0 ? (
                    <p className="text-muted-foreground py-4">
                      {t('nothingHere')}
                    </p>
                  ) : (
                    <VirtualizedCardGrid
                      items={filteredBooks}
                      selection={selection}
                      handleOpenDetails={openBook}
                    />
                  )}
                  {hasMoreBooks && (
                    <div className="flex flex-wrap items-center justify-center gap-3 py-4 text-sm text-muted-foreground">
                      <span>
                        {t('jellyfin_books_shown', {
                          shown: formatCount(mergedBooks.length),
                          total: formatCount(bookTotal),
                        })}
                      </span>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={loadMore}
                        disabled={loadingMore}
                      >
                        {loadingMore && <Spinner className="mr-2" />}
                        {t('jellyfin_load_more')}
                      </Button>
                    </div>
                  )}
                </TabsContent>
              </Tabs>
            )}
          </div>
        </TabsContent>

        <TabsContent value="reading">
          <div className="p-3">
            {isLoading ? (
              <div className="flex justify-center py-16">
                <Spinner className="size-8" />
              </div>
            ) : !plain && !picking ? (
              <HomeShelves
                library={library}
                index={index}
                onOpen={(item) =>
                  'page_count' in item
                    ? openBook(true, item, item.provider_id)
                    : openSeries(false, item)
                }
                onOpenShelf={onOpenShelf}
              />
            ) : (
              <>
                <h2 id="continueReading" className="text-xl font-semibold mb-3">
                  {t('continue_reading')}
                </h2>
                {filteredReadingBooks.length === 0 ? (
                  <p className="text-muted-foreground">{t('nothingHere')}</p>
                ) : (
                  <VirtualizedCardGrid
                    items={filteredReadingBooks}
                    selection={selection}
                    handleOpenDetails={openBook}
                  />
                )}
                <HomeShelves
                  library={library}
                  index={index}
                  onOpen={() => {}}
                  onOpenShelf={onOpenShelf}
                  except="reading"
                />
              </>
            )}
          </div>
        </TabsContent>

        <TabsContent value="downloads">
          <div className="p-3">
            {isLoading ? (
              <div className="flex justify-center py-16">
                <Spinner className="size-8" />
              </div>
            ) : filteredDownloadBooks.length === 0 ? (
              <p className="text-muted-foreground">{t('nothingHere')}</p>
            ) : (
              <VirtualizedCardGrid
                items={filteredDownloadBooks}
                selection={selection}
                handleOpenDetails={handleOpenDetails}
              />
            )}
          </div>
        </TabsContent>
      </Tabs>
      {selection && (
        <>
          <div className="h-32" />
          <BulkBar
            selection={selection}
            shown={
              activeTab === 'reading'
                ? filteredReadingBooks
                : activeTab === 'downloads'
                  ? filteredDownloadBooks
                  : activeAllSubTab === 'books'
                    ? filteredBooks
                    : filteredSeries
            }
            onDone={() => setPicking(false)}
            onChanged={onChanged}
          />
        </>
      )}
    </div>
  );
}

export default Home;
