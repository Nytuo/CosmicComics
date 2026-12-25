// noinspection HtmlUnknownTarget

import * as React from 'react';
import { FileUp } from 'lucide-react';
import { Spinner } from '@/components/ui/spinner';
import { Progress } from '@/components/ui/progress';
import { SidebarInset, SidebarProvider } from '@/components/ui/sidebar';
import { useTranslation } from 'react-i18next';
import HomeContainer, {
  type HomePreset,
} from '@/components/collectionner/home/Home.tsx';
import { useArrangement } from './home/homeLayout.ts';
import { conditionsOf } from './home/shelves.ts';
import IncognitoPill from '@/components/common/IncognitoPill.tsx';
import * as TauriAPI from '@/API/TauriAPI';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import BooksDetails from './details/BooksDetails.tsx';
import SeriesDetails from './details/SeriesDetails.tsx';
import { ToasterHandlerPromise } from '../common/ToasterHandler.tsx';
import UploadDialog from './dialogs/UploadDialog.tsx';
import APISelectorDialog from './dialogs/APISelectorDialog.tsx';

import DownloadersWrapperPage from './downloaders/DownloadersWrapperPage.tsx';
import AboutDialog from './dialogs/AboutDialog.tsx';
import SyncDialog from './dialogs/SyncDialog.tsx';
import * as SyncAPI from '@/API/SyncAPI';
import BookmarksDialog from './dialogs/BookmarksDialog.tsx';
import SettingsDialog from './dialogs/SettingsDialog.tsx';
import StreamingServerDialog from './dialogs/StreamingServerDialog.tsx';
import OrganizerDialog from './dialogs/OrganizerDialog.tsx';
import { AppSidebar } from './app-sidebar.tsx';
import MobileShell, {
  type MobileSection,
} from '@/components/mobile/MobileShell.tsx';
import MobileHome from '@/components/mobile/MobileHome.tsx';
import MobileOffline from '@/components/mobile/MobileOffline.tsx';
import { useMobileLayout } from '@/hooks/use-mobile-layout.ts';
import { IS_WEB } from '@/lib/platform';
import LibrariesPage from './LibrariesPage.tsx';
import ListsPage from './lists/ListsPage.tsx';
import TextSearchPage from './text/TextSearchPage.tsx';
import JellyfinBrowser, { NAV_KEY } from './jellyfin/JellyfinBrowser.tsx';
import OpdsBrowser, {
  OPDS_NAV_KEY,
  savedOpdsNav,
  type OpdsNav,
} from './opds/OpdsBrowser.tsx';
import type { JellyfinNav } from '@/API/jellyfinLibrary.ts';

const StatsPage = React.lazy(() => import('./stats/StatsPage.tsx'));

type BookOrSeries = DisplayBook | DisplaySeries;

interface ISearchElement {
  title: string;
  path: string;
  provider: any;
  type: string;
  series?: string;
  rawTitle: string;
}

export default function MiniDrawer({
  CosmicComicsTemp,
}: {
  CosmicComicsTemp: string;
}) {
  const { t } = useTranslation();
  const mobile = useMobileLayout();
  const [uploadOpen, setUploadOpen] = React.useState(false);
  const [openBookmarks, setOpenBookmarks] = React.useState(false);
  const [openSettings, setOpenSettings] = React.useState(false);
  const [openAbout, setOpenAbout] = React.useState(false);
  const [openSync, setOpenSync] = React.useState(false);
  const [openStreamingServer, setOpenStreamingServer] = React.useState(false);
  const [openOrganizer, setOpenOrganizer] = React.useState(false);
  const [showLibraries, setShowLibraries] = React.useState(false);
  const [downloadersOpen, setDownloadersOpen] = React.useState(false);
  const [jellyfinNav, setJellyfinNav] = React.useState<JellyfinNav | null>(
    () => {
      if (localStorage.getItem('collectionnerView') !== 'jellyfin') return null;
      try {
        return JSON.parse(sessionStorage.getItem(NAV_KEY) ?? 'null');
      } catch {
        return null;
      }
    }
  );
  const [opdsNav, setOpdsNav] = React.useState<OpdsNav | null>(savedOpdsNav);
  const [showStats, setShowStats] = React.useState(false);
  const [showOffline, setShowOffline] = React.useState(false);
  const [panel, setPanel] = React.useState<'lists' | 'text' | null>(null);
  const showLists = panel === 'lists';
  const showText = panel === 'text';
  const setShowLists = React.useCallback(
    (on: boolean) => setPanel(on ? 'lists' : null),
    []
  );
  const [refreshKey, setRefreshKey] = React.useState(0);
  const [openedList, setOpenedList] = React.useState('');
  const [preset, setPreset] = React.useState<HomePreset | null>(null);
  const { lists } = useArrangement();
  const [openDetails, setOpenDetails] = React.useState<{
    open: boolean;
    book: BookOrSeries;
    provider: any;
  } | null>(null);
  const [openSeries, setOpenSeries] = React.useState<{
    open: boolean;
    series: DisplaySeries;
    provider: any;
  } | null>(null);
  const [openAPISelector, setOpenAPISelector] = React.useState(false);
  const [breadcrumbs, setBreadcrumbs] = React.useState<
    { text: string; onClick: () => void }[]
  >([
    {
      text: t('HOME'),
      onClick: () => {
        setOpenDetails(null);
        setOpenSeries(null);
        handleRemoveBreadcrumbsTo(1);
      },
    },
  ]);
  const [isLoading, setIsLoading] = React.useState(false);
  const [searchOpen, _setSearchOpen] = React.useState(false);
  const [searchOptions, setSearchOptions] = React.useState<ISearchElement[]>(
    []
  );
  const [bookDiscoverProgress, _setBookDiscoverProgress] = React.useState({
    x: 0,
    of: 0,
    file: '',
  });
  const searchLoading = searchOpen && searchOptions.length === 0;

  const handleCloseUpload = () => {
    setUploadOpen(false);
  };
  const handleOpenUpload = () => {
    setUploadOpen(true);
  };

  const handleOpenDetails = (
    open: boolean,
    book: BookOrSeries,
    provider: any
  ) => {
    setShowLibraries(false);
    setJellyfinNav(null);
    setOpdsNav(null);
    setShowStats(false);
    setShowLists(false);
    setDownloadersOpen(false);
    setOpenSeries(null);
    setOpenDetails({ open: open, book: book, provider: provider });
  };

  const handleOpenSeries = (
    open: boolean,
    series: BookOrSeries,
    provider: any
  ) => {
    setShowLibraries(false);
    setJellyfinNav(null);
    setOpdsNav(null);
    setShowStats(false);
    setShowLists(false);
    setDownloadersOpen(false);
    setOpenDetails(null);
    setOpenSeries({
      open: open,
      series: series as DisplaySeries,
      provider: provider,
    });
  };

  const handleChangeToDetails = (
    _open: boolean,
    book: BookOrSeries,
    provider: any
  ) => {
    setOpenSeries(null);
    setOpenDetails({ open: true, book: book, provider: provider });
  };

  const handleChangeToSeries = (
    _open: boolean,
    series: BookOrSeries,
    provider: any
  ) => {
    setOpenDetails(null);
    setOpenSeries({
      open: true,
      series: series as DisplaySeries,
      provider: provider,
    });
    handleRemoveBreadcrumbsTo(1);
  };
  const handleAddBreadcrumbs = (text: string, onClick: () => void) => {
    setBreadcrumbs([...breadcrumbs, { text: text, onClick: onClick }]);
  };
  const handleRemoveBreadcrumbsTo = (index: number) => {
    setBreadcrumbs(breadcrumbs.slice(0, index));
  };

  const handleOpenDownloaders = () => {
    setOpenDetails(null);
    setOpenSeries(null);
    setShowLibraries(false);
    setJellyfinNav(null);
    setOpdsNav(null);
    setShowStats(false);
    setShowLists(false);
    setDownloadersOpen(true);
  };

  React.useEffect(() => {
    localStorage.removeItem('collectionnerView');
  }, []);

  // Paired devices tell where reading went on while this one was elsewhere.
  React.useEffect(() => {
    if (IS_WEB) return;
    const changed = SyncAPI.onLibraryChanged(() => setRefreshKey((k) => k + 1));
    const onShow = () => {
      if (document.visibilityState === 'visible') {
        SyncAPI.syncNow().catch(() => {});
      }
    };
    document.addEventListener('visibilitychange', onShow);
    return () => {
      document.removeEventListener('visibilitychange', onShow);
      changed.then((stop) => stop()).catch(() => {});
    };
  }, []);

  React.useEffect(() => {
    if (!searchLoading) {
      return undefined;
    }

    if (searchOptions.length === 0) {
      (async () => {
        try {
          const allOptions: ISearchElement[] = [];
          const books = await TauriAPI.getAllBooks();
          for (const book of books) {
            allOptions.push({
              title: book.title,
              path: book.path,
              provider: book.provider_id,
              type: 'book',
              series: book.series_id ?? '',
              rawTitle: book.title,
            });
          }
          const series = await TauriAPI.getAllSeries();
          for (const s of series) {
            allOptions.push({
              title: s.title,
              path: s.path,
              provider: s.provider_id,
              type: 'series',
              series: s.title,
              rawTitle: s.title,
            });
          }
          setSearchOptions(allOptions);
        } catch {
          // ignore
        }
      })();
    }
  }, [searchLoading, searchOptions.length]);

  React.useEffect(() => {
    if (!searchOpen) {
      setSearchOptions([]);
    }
  }, [searchOpen]);

  const sidebarActions = IS_WEB
    ? []
    : [
        {
          label: t('open_file'),
          icon: FileUp,
          action: () => handleOpenUpload(),
        },
      ];

  function setOpenHome() {
    setOpenDetails(null);
    setOpenSeries(null);
    setShowLibraries(false);
    setJellyfinNav(null);
    setOpdsNav(null);
    setShowStats(false);
    setShowLists(false);
    setShowOffline(false);
    setDownloadersOpen(false);
    setIsLoading(false);
    handleRemoveBreadcrumbsTo(1);
  }

  function setOpenLibraries() {
    setOpenDetails(null);
    setOpenSeries(null);
    setShowLibraries(true);
    setJellyfinNav(null);
    setOpdsNav(null);
    setShowStats(false);
    setShowLists(false);
    setShowOffline(false);
    setDownloadersOpen(false);
    setIsLoading(false);
  }

  function setOpenStats() {
    setOpenDetails(null);
    setOpenSeries(null);
    setShowLibraries(false);
    setJellyfinNav(null);
    setOpdsNav(null);
    setDownloadersOpen(false);
    setIsLoading(false);
    setShowOffline(false);
    setShowLists(false);
    setShowStats(true);
  }

  function setOpenText() {
    setOpenLists();
    setPanel('text');
  }
  function setOpenLists() {
    setOpenHome();
    setShowLists(true);
  }

  /** A list or a saved filter, from the menu or a shelf. */
  function openShelf(id: string) {
    const list = lists.find((l) => l.id === id);
    if (!list) return;
    if (list.filter) {
      setPreset({ filter: conditionsOf(list), nonce: Date.now() });
      setOpenHome();
    } else {
      sessionStorage.setItem('lists.open', id);
      setOpenLists();
      setOpenedList(id);
    }
  }

  function setOpenOffline() {
    setOpenDetails(null);
    setOpenSeries(null);
    setShowLibraries(false);
    setJellyfinNav(null);
    setOpdsNav(null);
    setShowStats(false);
    setShowLists(false);
    setDownloadersOpen(false);
    setIsLoading(false);
    setShowOffline(true);
  }

  function setOpenJellyfin(nav: JellyfinNav) {
    setOpenDetails(null);
    setOpenSeries(null);
    setShowLibraries(false);
    setJellyfinNav(nav);
    setOpdsNav(null);
    setShowStats(false);
    setShowLists(false);
    setShowOffline(false);
    setDownloadersOpen(false);
    setIsLoading(false);
  }

  const goBack = () => {
    if (breadcrumbs.length > 1) {
      breadcrumbs[breadcrumbs.length - 2].onClick();
    } else {
      setOpenHome();
    }
  };

  const extractMissingImages = () => {
    const promise = TauriAPI.fillBlankImages();
    ToasterHandlerPromise(
      promise,
      t('extracting_cover'),
      t('cover_extraction_completed'),
      t('error')
    );
  };

  const loadingOverlay =
    isLoading && bookDiscoverProgress.of !== 0 ? (
      <div className="fixed inset-0 z-50 flex items-center justify-center bg-background/90">
        <div className="text-center mx-[10%] w-full max-w-xl">
          <Progress
            value={(bookDiscoverProgress.x * 100) / bookDiscoverProgress.of}
          />
          <p className="mt-3 text-sm text-muted-foreground">
            {t('overlaymsg_discover_file')} {bookDiscoverProgress.file} (
            {bookDiscoverProgress.x} / {bookDiscoverProgress.of})
          </p>
        </div>
      </div>
    ) : isLoading && bookDiscoverProgress.of === 0 ? (
      <div className="fixed inset-0 z-50 flex items-center justify-center bg-background/90">
        <div className="text-center">
          <Spinner className="size-8" />
          <p className="mt-3 text-sm text-muted-foreground">
            {t('overlaymsg_takecare')}
          </p>
        </div>
      </div>
    ) : null;

  const pageKey =
    openSeries && openSeries.open
      ? `series:${openSeries.series.id}`
      : openDetails && openDetails.open
        ? `details:${openDetails.book.id}`
        : showStats
          ? 'stats'
          : showLists
            ? 'lists'
            : showText
              ? 'text'
              : jellyfinNav
                ? `jellyfin:${jellyfinNav.serverId}:${jellyfinNav.trail[jellyfinNav.trail.length - 1]?.id ?? ''}:${jellyfinNav.bookId ?? ''}`
                : showLibraries
                  ? 'libraries'
                  : downloadersOpen
                    ? 'downloaders'
                    : mobile && showOffline
                      ? 'offline'
                      : 'home';

  React.useEffect(() => {
    window.scrollTo(0, 0);
  }, [pageKey]);

  const page =
    openSeries && openSeries.open ? (
      <SeriesDetails
        stateSeries={openSeries}
        handleAddBreadcrumbs={handleAddBreadcrumbs}
        handleChangeToDetails={handleChangeToDetails}
        handleChangeToSeries={handleChangeToSeries}
        onDelete={() => setOpenHome()}
        onBack={goBack}
      />
    ) : openDetails && openDetails.open ? (
      <BooksDetails
        stateDetails={openDetails}
        handleAddBreadcrumbs={handleAddBreadcrumbs}
        onDelete={() => setOpenHome()}
        onBack={goBack}
      />
    ) : showStats ? (
      <React.Suspense
        fallback={
          <div className="flex justify-center p-10">
            <Spinner className="size-8" />
          </div>
        }
      >
        <StatsPage />
      </React.Suspense>
    ) : showText ? (
      <TextSearchPage />
    ) : showLists ? (
      <ListsPage
        key={openedList}
        onOpenBook={(book) => handleOpenDetails(true, book, book.provider_id)}
        onOpenSeries={(series) =>
          handleOpenSeries(true, series, series.provider_id)
        }
      />
    ) : jellyfinNav ? (
      <JellyfinBrowser
        key={`${jellyfinNav.serverId}:${jellyfinNav.trail[jellyfinNav.trail.length - 1]?.id ?? ''}:${jellyfinNav.bookId ?? ''}`}
        nav={jellyfinNav}
        onExit={() => {
          sessionStorage.removeItem(NAV_KEY);
          setOpenHome();
        }}
      />
    ) : opdsNav ? (
      <OpdsBrowser
        key={opdsNav.catalog.id}
        nav={opdsNav}
        onExit={() => {
          sessionStorage.removeItem(OPDS_NAV_KEY);
          setOpenLibraries();
        }}
      />
    ) : showLibraries ? (
      <LibrariesPage
        onOpenOpds={(catalog) => {
          setOpenHome();
          setOpdsNav({ catalog, steps: [{ link: null }] });
        }}
      />
    ) : downloadersOpen ? (
      <DownloadersWrapperPage CosmicComicsTemp={CosmicComicsTemp} />
    ) : mobile && showOffline ? (
      <MobileOffline
        handleOpenDetails={handleOpenDetails}
        onOpenJellyfin={setOpenJellyfin}
        CosmicComicsTemp={CosmicComicsTemp}
        refreshKey={refreshKey}
      />
    ) : mobile ? (
      <MobileHome
        handleOpenDetails={handleOpenDetails}
        handleOpenSeries={handleOpenSeries}
        onOpenJellyfin={setOpenJellyfin}
        onOpenLibraries={() => setOpenLibraries()}
        onImport={handleOpenUpload}
        CosmicComicsTemp={CosmicComicsTemp}
        refreshKey={refreshKey}
        onOpenShelf={openShelf}
        onChanged={() => setRefreshKey((k) => k + 1)}
        preset={preset}
      />
    ) : (
      <HomeContainer
        handleOpenDetails={handleOpenDetails}
        handleOpenSeries={handleOpenSeries}
        onOpenAPISelector={() => setOpenAPISelector(true)}
        CosmicComicsTemp={CosmicComicsTemp}
        refreshKey={refreshKey}
        onOpenJellyfin={setOpenJellyfin}
        onOpenLibraries={() => setOpenLibraries()}
        onOpenShelf={openShelf}
        onChanged={() => setRefreshKey((k) => k + 1)}
        preset={preset}
      />
    );

  const mobileSection: MobileSection = showStats
    ? 'stats'
    : showOffline
      ? 'offline'
      : showLibraries || downloadersOpen || panel
        ? 'more'
        : 'home';
  const detailsOpen = !!(openSeries?.open || openDetails?.open);
  const mobileTitle = openSeries?.open
    ? openSeries.series.title
    : openDetails?.open
      ? openDetails.book.title
      : showLibraries
        ? t('nav_library')
        : showText
          ? t('dialogue_search')
          : showLists
            ? t('lists')
            : showStats
              ? t('stats_title')
              : showOffline
                ? t('nav_offline')
                : downloadersOpen
                  ? t('downloaders')
                  : jellyfinNav
                    ? 'Jellyfin'
                    : t('HOME');

  return (
    <>
      <UploadDialog
        openModal={uploadOpen}
        onClose={handleCloseUpload}
        onImported={() => {
          setOpenHome();
          setRefreshKey((k) => k + 1);
        }}
      />
      <IncognitoPill />
      <AboutDialog openModal={openAbout} onClose={() => setOpenAbout(false)} />
      <SyncDialog
        open={openSync}
        onClose={() => setOpenSync(false)}
        onLibraryChanged={() => setRefreshKey((k) => k + 1)}
      />
      <BookmarksDialog
        openModal={openBookmarks}
        onClose={() => setOpenBookmarks(false)}
      />
      <SettingsDialog
        openModal={openSettings}
        onClose={() => setOpenSettings(false)}
        onSyncComplete={() => setRefreshKey((k) => k + 1)}
      />
      {!mobile && !IS_WEB && (
        <>
          <StreamingServerDialog
            open={openStreamingServer}
            onClose={() => setOpenStreamingServer(false)}
          />
          <OrganizerDialog
            open={openOrganizer}
            onClose={() => setOpenOrganizer(false)}
            onComplete={() => setRefreshKey((k) => k + 1)}
          />
        </>
      )}
      <APISelectorDialog
        openModal={openAPISelector}
        onClose={() => {
          setOpenAPISelector(false);
        }}
      />

      {mobile ? (
        <MobileShell
          section={mobileSection}
          title={mobileTitle}
          onBack={detailsOpen ? goBack : undefined}
          onNavigate={(next) => {
            if (next === 'home') {
              setPreset(null);
              setOpenHome();
            } else if (next === 'offline') setOpenOffline();
            else setOpenStats();
          }}
          onImport={handleOpenUpload}
          onAddManual={() => setOpenAPISelector(true)}
          onOpenBookmarks={() => setOpenBookmarks(true)}
          onOpenSettings={() => setOpenSettings(true)}
          onOpenDownloaders={handleOpenDownloaders}
          onOpenAbout={() => setOpenAbout(true)}
          onOpenSync={() => setOpenSync(true)}
          onOpenLibraries={() => setOpenLibraries()}
          onOpenLists={setOpenLists}
          onOpenShelf={openShelf}
          onOpenText={setOpenText}
          onOpenJellyfin={setOpenJellyfin}
          onExtractMissingImages={extractMissingImages}
        >
          {loadingOverlay}
          {page}
        </MobileShell>
      ) : (
        <SidebarProvider>
          <AppSidebar
            className="sticky top-0 h-svh overflow-y-auto"
            sidebarActions={sidebarActions}
            onOpenBookmarks={() => setOpenBookmarks(true)}
            onOpenSettings={() => setOpenSettings(true)}
            onOpenDownloaders={() => handleOpenDownloaders()}
            onOpenAbout={() => setOpenAbout(true)}
            onOpenHome={() => {
              setPreset(null);
              setOpenHome();
            }}
            onOpenLibraries={() => setOpenLibraries()}
            onOpenStats={() => setOpenStats()}
            onOpenLists={setOpenLists}
            onOpenShelf={openShelf}
            onOpenText={setOpenText}
            onOpenSync={() => setOpenSync(true)}
            onOpenStreamingServer={() => setOpenStreamingServer(true)}
            onOpenOrganizer={() => setOpenOrganizer(true)}
            onExtractMissingImages={extractMissingImages}
          />

          <SidebarInset>
            <div className="p-2"></div>
            <div className="flex flex-1 flex-col gap-4 p-4 pt-0">
              {loadingOverlay}
              {page}
            </div>
          </SidebarInset>
        </SidebarProvider>
      )}
    </>
  );
}
