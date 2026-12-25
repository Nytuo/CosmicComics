import * as React from 'react';
import { widgetAfterReading } from '@/lib/homeWidget.ts';
import { useTranslation } from 'react-i18next';
import { convertFileSrc, isServerItem } from '@/lib/backend';
import ePub, { EpubCFI, type Book, type NavItem, type Rendition } from 'epubjs';
import {
  BookMarked,
  ChevronLeft,
  ChevronRight,
  Copy,
  Highlighter,
  List,
  NotebookPen,
  Search,
  Type,
} from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Slider } from '@/components/ui/slider.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import {
  Sheet,
  SheetContent,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import { useWakeLock } from '@/components/viewer/shared/useWakeLock.ts';
import * as TauriAPI from '@/API/TauriAPI';
import * as JellyfinAPI from '@/API/JellyfinAPI';
import { isIncognito } from '@/lib/incognito.ts';
import { ReadingSessionTracker } from '@/API/StatsAPI';
import { resolveSessionMeta } from '@/utils/readingSession';
import {
  THEMES,
  applySettings,
  loadSettings,
  saveSettings,
  styleDocument,
  type EpubSettings,
} from './settings.ts';
import SettingsPanel from './SettingsPanel.tsx';
import SearchPanel from './SearchPanel.tsx';
import NotesPanel, { ColorPicker } from './NotesPanel.tsx';
import { DEFAULT_COLOR, useAnnotations } from './useAnnotations.ts';

const LOCATION_SIZE = 1024;
const SAVE_DELAY_MS = 1500;
const FINISHED_FRACTION = 0.98;
/** Positions this close are the same: other devices count in hundredths. */
const SAME_PLACE = 0.015;
const SWIPE_MIN = 50;
/** Share of the width that turns the page when touched, on each side. */
const EDGE = 0.25;
const FOUND_MARK_MS = 4000;

type Panel = 'contents' | 'search' | 'notes' | 'settings';

interface Selected {
  place: string;
  quote: string;
}

interface Place {
  fraction: number;
  chapter: string;
  page: number;
  pages: number;
}

async function serverFraction(bookId: string | undefined): Promise<number> {
  if (!bookId) return 0;
  const book = await TauriAPI.getBookById(bookId).catch(() => null);
  const progress = book?.reading_progress;
  return progress && progress.page_count > 1
    ? progress.last_page / progress.page_count
    : 0;
}

const withoutHash = (href: string) => href.split('#')[0];

/** Title of the chapter each file of the book is in. */
function chapterFinder(book: Book, toc: NavItem[]) {
  const titles = new Map<string, string>();
  const visit = (items: NavItem[]) => {
    for (const item of items) {
      const section = book.spine.get(withoutHash(item.href)) as unknown as {
        href: string;
      } | null;
      const href = section?.href ?? withoutHash(item.href);
      if (!titles.has(href)) titles.set(href, item.label.trim());
      visit(item.subitems ?? []);
    }
  };
  visit(toc);
  const files = (book.spine as unknown as { spineItems: { href: string }[] })
    .spineItems;
  let current = '';
  const known = new Map(
    files.map(({ href }) => {
      current = titles.get(href) ?? current;
      return [href, current];
    })
  );
  return (href: string) => known.get(withoutHash(href)) ?? '';
}

export default function EpubReader({ path }: { path: string }) {
  const { t } = useTranslation();
  const host = React.useRef<HTMLDivElement>(null);
  const [view, setView] = React.useState<Rendition | null>(null);
  const [book, setBook] = React.useState<Book | null>(null);
  const [bookRef, setBookRef] = React.useState<string | null>(null);
  const [title, setTitle] = React.useState('');
  const [toc, setToc] = React.useState<NavItem[]>([]);
  const [rightToLeft, setRightToLeft] = React.useState(false);
  const [settings, setSettings] = React.useState<EpubSettings>(loadSettings);
  const [place, setPlace] = React.useState<Place>({
    fraction: 0,
    chapter: '',
    page: 0,
    pages: 0,
  });
  const [ready, setReady] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const [bars, setBars] = React.useState(true);
  const [panel, setPanel] = React.useState<Panel | null>(null);
  const [query, setQuery] = React.useState('');
  const [selected, setSelected] = React.useState<Selected | null>(null);
  const [openedNote, setOpenedNote] = React.useState<string | null>(null);
  const noteTouched = React.useRef(0);
  const chapterOf = React.useMemo(
    () => (book ? chapterFinder(book, toc) : () => ''),
    [book, toc]
  );
  useWakeLock(true);

  const notes = useAnnotations(bookRef, view, (id) => {
    noteTouched.current = Date.now();
    setOpenedNote(id);
    setPanel('notes');
  });
  const ordered = React.useMemo(() => {
    const cfi = new EpubCFI();
    return [...notes.annotations].sort((a, b) => {
      try {
        return cfi.compare(a.place, b.place);
      } catch {
        return 0;
      }
    });
  }, [notes.annotations]);

  // What the pages call, always up to date.
  const latest = React.useRef({ settings, chapterOf, rightToLeft });
  React.useLayoutEffect(() => {
    latest.current = { settings, chapterOf, rightToLeft };
  });

  const turn = React.useCallback(
    (side: 'left' | 'right') => {
      setSelected(null);
      if ((side === 'right') !== latest.current.rightToLeft) view?.next();
      else view?.prev();
    },
    [view]
  );
  const turnRef = React.useRef(turn);
  React.useLayoutEffect(() => {
    turnRef.current = turn;
  });

  React.useEffect(() => {
    if (!host.current) return;
    const container = host.current;
    let disposed = false;
    let opened: Book | null = null;
    const cfiKey = `epub.cfi:${path}`;
    const jellyfin = JellyfinAPI.readJellyfinSession();
    let libraryId: string | undefined;
    let tracker: ReadingSessionTracker | null = null;
    let saveTimer: number | undefined;
    let pending: { fraction: number; index: number; total: number } | null =
      null;
    let finishedSent = false;

    const flush = () => {
      window.clearTimeout(saveTimer);
      const report = pending;
      pending = null;
      if (!report) return;
      if (jellyfin) {
        JellyfinAPI.reportFraction(
          jellyfin.serverId,
          jellyfin.itemId,
          report.fraction
        ).catch((e) => console.warn('Jellyfin progress not saved:', e));
      } else if (libraryId) {
        TauriAPI.updateReadingProgress(libraryId, report.index, report.total)
          .then(() => widgetAfterReading())
          .catch(() => {});
        if (report.fraction >= FINISHED_FRACTION && !finishedSent) {
          finishedSent = true;
          TauriAPI.markWhileReading('read', libraryId).catch(() => {});
        }
      }
    };

    const listen = (rendition: Rendition) => {
      let start: { x: number; y: number } | null = null;
      let swiped = 0;
      let touched = 0;
      rendition.on('touchstart', (e: TouchEvent) => {
        const touch = e.changedTouches[0];
        touched = Date.now();
        start = { x: touch.clientX, y: touch.clientY };
      });
      rendition.on('touchend', (e: TouchEvent) => {
        const touch = e.changedTouches[0];
        const from = start;
        start = null;
        const doc = (e.target as Node | null)?.ownerDocument;
        if (!from || latest.current.settings.scroll) return;
        if (doc?.getSelection()?.toString()) return;
        const dx = touch.clientX - from.x;
        const dy = touch.clientY - from.y;
        if (Math.abs(dx) >= SWIPE_MIN && Math.abs(dx) > Math.abs(dy) * 1.5) {
          swiped = Date.now();
          turnRef.current(dx < 0 ? 'right' : 'left');
        }
      });
      rendition.on('click', (e: MouseEvent) => {
        const target = e.target as Element | null;
        const doc = target?.ownerDocument;
        if (!doc || target.closest?.('a')) return;
        if (doc.getSelection()?.toString()) return;
        setSelected(null);
        // The page is a wide strip of which the window shows a part.
        const frame = doc.defaultView?.frameElement?.getBoundingClientRect();
        const box = container.getBoundingClientRect();
        const share = ((frame?.left ?? 0) + e.clientX - box.left) / box.width;
        const byTouch = Date.now() - touched < 700;
        const act = () => {
          const now = Date.now();
          if (now - noteTouched.current < 600 || now - swiped < 400) return;
          if (doc.getSelection()?.toString()) return;
          if (!byTouch || latest.current.settings.scroll) {
            setBars((shown) => !shown);
          } else if (share < EDGE) turnRef.current('left');
          else if (share > 1 - EDGE) turnRef.current('right');
          else setBars((shown) => !shown);
        };
        // With a mouse, a click may be the start of a double click on a word.
        window.setTimeout(act, byTouch ? 20 : 300);
      });
      rendition.on('keyup', onKey);
      rendition.on('selected', (cfi: string, contents: { window: Window }) => {
        const quote = contents.window.getSelection()?.toString().trim() ?? '';
        setSelected(quote ? { place: cfi, quote } : null);
      });
    };

    const onKey = (e: KeyboardEvent) => {
      const target = e.target as Element | null;
      if (target?.closest?.('input, textarea, select, [role="slider"]')) return;
      if (e.key === 'ArrowRight' || e.key === 'PageDown') {
        turnRef.current('right');
      }
      if (e.key === 'ArrowLeft' || e.key === 'PageUp') turnRef.current('left');
      if (e.key === 'Escape') setSelected(null);
    };

    (async () => {
      try {
        const meta = await resolveSessionMeta(path);
        if (meta.source === 'local' && !meta.bookRef.startsWith('file:')) {
          libraryId = meta.bookRef;
        }
        const data = await (await fetch(convertFileSrc(path))).arrayBuffer();
        if (disposed) return;
        tracker = new ReadingSessionTracker(meta);
        setTitle(meta.title);
        setBookRef(meta.bookRef);
        opened = ePub(data);
        const current = opened;
        setBook(current);
        const [nav, metadata] = await Promise.all([
          current.loaded.navigation,
          current.loaded.metadata,
          current.loaded.spine,
        ]);
        if (disposed) return;
        setToc(nav.toc);
        if (metadata.title) setTitle(metadata.title);
        setRightToLeft(
          (metadata as unknown as { direction?: string }).direction === 'rtl'
        );

        const { settings: chosen } = latest.current;
        const rendition = current.renderTo(container, {
          width: '100%',
          height: '100%',
          flow: chosen.scroll ? 'scrolled-doc' : 'paginated',
          spread: chosen.twoColumns ? 'auto' : 'none',
          minSpreadWidth: 1000,
          allowScriptedContent: false,
        });
        rendition.hooks.content.register((contents: { document: Document }) =>
          styleDocument(contents.document, latest.current.settings)
        );

        const savedCfi = localStorage.getItem(cfiKey);
        // A server knows where the user stopped on any device, this one only
        // knows about itself.
        const onServer = !jellyfin && isServerItem(path);
        const savedFraction = onServer
          ? await serverFraction(libraryId)
          : Number(localStorage.getItem('currentFraction') ?? 0);
        // A place from an older version of the file may not exist any more.
        await rendition
          .display(savedCfi ?? undefined)
          .catch(() => rendition.display());
        if (disposed) return;
        setReady(true);
        setView(rendition);
        tracker.start();
        listen(rendition);

        const onRelocated = (location: any) => {
          if (!location?.start?.cfi) return;
          const cfi: string = location.start.cfi;
          const total = current.locations.length();
          // The last page starts before the end, which is reached with it.
          const fraction = location.atEnd
            ? 1
            : total > 0
              ? current.locations.percentageFromCfi(cfi)
              : 0;
          const index = location.atEnd
            ? total
            : total > 0
              ? Number(current.locations.locationFromCfi(cfi))
              : 0;
          setPlace((old) => ({
            fraction: total > 0 ? fraction : old.fraction,
            chapter: latest.current.chapterOf(location.start.href),
            page: location.start.displayed?.page ?? 0,
            pages: location.start.displayed?.total ?? 0,
          }));
          if (!isIncognito()) localStorage.setItem(cfiKey, cfi);
          if (total > 0) {
            tracker?.update(index, total);
            pending = { fraction, index, total };
            window.clearTimeout(saveTimer);
            saveTimer = window.setTimeout(flush, SAVE_DELAY_MS);
          }
        };

        await current.ready;
        await current.locations.generate(LOCATION_SIZE);
        if (disposed) return;
        const here = (rendition.currentLocation() as any)?.start?.cfi;
        const elsewhere =
          savedFraction > 0 &&
          savedFraction <= 1 &&
          Math.abs(
            (here ? current.locations.percentageFromCfi(here) : 0) -
              savedFraction
          ) > SAME_PLACE;
        if (elsewhere) {
          await rendition.display(
            current.locations.cfiFromPercentage(savedFraction)
          );
        }
        onRelocated(rendition.currentLocation());
        rendition.on('relocated', onRelocated);
      } catch (e) {
        if (!disposed) setError(String(e));
      }
    })();

    const onHide = () => {
      if (document.visibilityState === 'hidden') flush();
    };
    document.addEventListener('keyup', onKey);
    document.addEventListener('visibilitychange', onHide);
    window.addEventListener('pagehide', flush);

    return () => {
      disposed = true;
      document.removeEventListener('keyup', onKey);
      document.removeEventListener('visibilitychange', onHide);
      window.removeEventListener('pagehide', flush);
      flush();
      tracker?.stop();
      setView(null);
      setBook(null);
      opened?.destroy();
    };
  }, [path]);

  // Margins, rotations and windows all change the size of the page.
  React.useEffect(() => {
    if (!view || !host.current) return;
    const element = host.current;
    let size = `${element.clientWidth}x${element.clientHeight}`;
    let timer: number | undefined;
    const observer = new ResizeObserver(() => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        const now = `${element.clientWidth}x${element.clientHeight}`;
        if (now === size) return;
        size = now;
        view.resize(element.clientWidth, element.clientHeight);
      }, 150);
    });
    observer.observe(element);
    return () => {
      window.clearTimeout(timer);
      observer.disconnect();
    };
  }, [view]);

  const applied = React.useRef(settings);
  React.useEffect(() => {
    saveSettings(settings);
    if (!view) return;
    // Sliders send many values on their way.
    const timer = window.setTimeout(() => {
      applySettings(view, settings, applied.current);
      applied.current = settings;
    }, 120);
    return () => window.clearTimeout(timer);
  }, [settings, view]);

  const clearSelection = () => {
    for (const contents of (view?.getContents() ?? []) as unknown as {
      window: Window;
    }[]) {
      contents.window.getSelection()?.removeAllRanges();
    }
    setSelected(null);
  };

  const mark = (color: string, write = false) => {
    if (!selected) return;
    const note = notes.add({ ...selected, chapter: place.chapter }, color);
    clearSelection();
    if (write && note) {
      setOpenedNote(note.id);
      setPanel('notes');
    }
  };

  const goTo = (target: string, flash = false) => {
    setPanel(null);
    view?.display(target).then(() => {
      if (!flash) return;
      const type = 'highlight';
      view.annotations.highlight(target, {}, undefined, 'epub-found', {
        fill: '#fb923c',
        'fill-opacity': '0.5',
      });
      window.setTimeout(
        () => view.annotations.remove(target, type),
        FOUND_MARK_MS
      );
    });
  };

  const colors = THEMES[settings.theme];
  const gutter = `max(0.75rem, ${settings.margin}%)`;
  const tools = [
    ['contents', List, 'epub_contents'],
    ['search', Search, 'epub_search'],
    ['notes', Highlighter, 'epub_notes'],
    ['settings', Type, 'epub_settings'],
  ] as const;

  return (
    <div
      className="fixed inset-0"
      style={{ background: colors.bg, color: colors.fg }}
    >
      {/* The bars go over the margins: showing them must not move the text. */}
      <div
        className="absolute"
        style={{
          top: 'calc(env(safe-area-inset-top) + 3rem)',
          bottom: 'calc(env(safe-area-inset-bottom) + 3rem)',
          left: gutter,
          right: gutter,
        }}
      >
        <div ref={host} className="size-full" />
      </div>
      {!bars && ready && (
        <p
          aria-hidden
          className="pointer-events-none absolute inset-x-4 bottom-[calc(env(safe-area-inset-bottom)+0.75rem)] flex justify-between gap-4 text-xs opacity-60"
        >
          <span className="truncate">{place.chapter}</span>
          <span className="shrink-0 tabular-nums">
            {place.pages > 0 && `${place.page} / ${place.pages} · `}
            {Math.round(place.fraction * 100)}%
          </span>
        </p>
      )}

      {!ready && !error && (
        <div className="absolute inset-0 flex items-center justify-center">
          <Spinner className="size-8" />
        </div>
      )}
      {error && (
        <p className="absolute inset-0 flex items-center justify-center p-6 text-center text-sm text-destructive">
          {error}
        </p>
      )}
      {(['left', 'right'] as const).map((side) => (
        <button
          key={side}
          type="button"
          aria-label={t(
            (side === 'right') !== rightToLeft ? 'go_next' : 'go_previous'
          )}
          className={`absolute inset-y-16 hidden w-10 items-center justify-center opacity-20 hover:opacity-100 focus-visible:opacity-100 md:flex ${side === 'left' ? 'left-0' : 'right-0'}`}
          onClick={() => turn(side)}
        >
          {side === 'left' ? (
            <ChevronLeft className="h-6 w-6" />
          ) : (
            <ChevronRight className="h-6 w-6" />
          )}
        </button>
      ))}

      {(bars || error) && (
        <header className="absolute inset-x-0 top-0 flex items-center gap-1 border-b bg-background/95 px-2 pt-[max(0.25rem,env(safe-area-inset-top))] pb-1 text-foreground backdrop-blur">
          <Button
            variant="ghost"
            size="icon"
            aria-label={t('go_back')}
            title={t('go_back')}
            onClick={() => (window.location.href = '/collectionner')}
          >
            <BookMarked className="h-5 w-5" />
          </Button>
          <p className="min-w-0 flex-1 truncate px-2 text-center text-sm">
            {title}
          </p>
          {tools.map(([name, Icon, label]) => (
            <Button
              key={name}
              variant="ghost"
              size="icon"
              aria-label={t(label)}
              title={t(label)}
              disabled={!ready}
              onClick={() => {
                setOpenedNote(null);
                setPanel(name);
              }}
            >
              <Icon className="h-5 w-5" />
            </Button>
          ))}
        </header>
      )}

      {bars && (
        <footer className="absolute inset-x-0 bottom-0 flex items-center gap-3 border-t bg-background/95 px-4 pt-2 pb-[max(0.5rem,env(safe-area-inset-bottom))] text-foreground">
          <span className="hidden max-w-[30%] shrink-0 truncate text-sm text-muted-foreground sm:block">
            {place.chapter}
          </span>
          <Slider
            aria-label={t('epub_position')}
            dir={rightToLeft ? 'rtl' : 'ltr'}
            value={[Math.round(place.fraction * 1000)]}
            min={0}
            max={1000}
            step={1}
            onValueChange={([value]) =>
              setPlace((old) => ({ ...old, fraction: value / 1000 }))
            }
            onValueCommit={([value]) => {
              if (book && book.locations.length() > 0) {
                view?.display(book.locations.cfiFromPercentage(value / 1000));
              }
            }}
          />
          <span className="w-12 text-right text-sm tabular-nums">
            {Math.round(place.fraction * 100)}%
          </span>
        </footer>
      )}

      {selected && (
        <div
          role="toolbar"
          aria-label={t('epub_selection')}
          className="absolute bottom-[calc(env(safe-area-inset-bottom)+3.75rem)] left-1/2 flex max-w-[95vw] -translate-x-1/2 items-center gap-2 rounded-full border bg-popover px-4 py-2 text-popover-foreground shadow-lg"
        >
          <ColorPicker onPick={(color) => mark(color)} />
          <Button
            variant="ghost"
            size="icon"
            aria-label={t('epub_note_add')}
            title={t('epub_note_add')}
            onClick={() => mark(DEFAULT_COLOR, true)}
          >
            <NotebookPen className="h-4 w-4" />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            aria-label={t('server_copy')}
            title={t('server_copy')}
            onClick={() => {
              navigator.clipboard.writeText(selected.quote).then(
                () => ToasterHandler(t('server_copied'), 'success'),
                (e) => ToasterHandler(String(e), 'error')
              );
              clearSelection();
            }}
          >
            <Copy className="h-4 w-4" />
          </Button>
        </div>
      )}

      <Sheet open={panel !== null} onOpenChange={(o) => !o && setPanel(null)}>
        <SheetContent
          side={panel === 'contents' ? 'left' : 'right'}
          className="w-[22rem] max-w-[90vw] overflow-y-auto pb-[env(safe-area-inset-bottom)] pt-[env(safe-area-inset-top)]"
          aria-describedby={undefined}
        >
          <SheetHeader>
            <SheetTitle>
              {t(
                tools.find(([name]) => name === panel)?.[2] ?? 'epub_contents'
              )}
            </SheetTitle>
          </SheetHeader>
          {panel === 'contents' && (
            <TocList items={toc} current={place.chapter} onPick={goTo} />
          )}
          {panel === 'search' && book && (
            <SearchPanel
              book={book}
              chapterOf={chapterOf}
              query={query}
              onQuery={setQuery}
              onPick={(cfi) => goTo(cfi, true)}
            />
          )}
          {panel === 'notes' && (
            <NotesPanel
              title={title}
              notes={ordered}
              opened={openedNote}
              onGo={goTo}
              onSave={notes.save}
              onRemove={notes.remove}
            />
          )}
          {panel === 'settings' && (
            <SettingsPanel
              settings={settings}
              onChange={(change) => setSettings((s) => ({ ...s, ...change }))}
            />
          )}
        </SheetContent>
      </Sheet>
    </div>
  );
}

function TocList({
  items,
  current,
  onPick,
  depth = 0,
}: {
  items: NavItem[];
  current: string;
  onPick: (href: string) => void;
  depth?: number;
}) {
  return (
    <ul className="space-y-1 px-4 pb-4">
      {items.map((item) => (
        <li key={item.id ?? item.href}>
          <button
            type="button"
            className="w-full rounded px-2 py-1.5 text-left text-sm hover:bg-accent aria-current:font-semibold"
            aria-current={item.label.trim() === current || undefined}
            style={{ paddingLeft: `${0.5 + depth}rem` }}
            onClick={() => onPick(item.href)}
          >
            {item.label.trim()}
          </button>
          {item.subitems && item.subitems.length > 0 && (
            <TocList
              items={item.subitems}
              current={current}
              onPick={onPick}
              depth={depth + 1}
            />
          )}
        </li>
      ))}
    </ul>
  );
}
