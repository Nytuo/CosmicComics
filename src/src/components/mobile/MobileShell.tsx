import * as React from 'react';
import {
  Bookmark,
  CloudDownload,
  CloudOff,
  FilePlus2,
  FileUp,
  ImageIcon,
  Info,
  LibraryBig,
  ListOrdered,
  ScanText,
  LogOut,
  Plus,
  Lightbulb,
  RefreshCcw,
  Settings,
  Sparkles,
  VenetianMask,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { openUrl } from '@tauri-apps/plugin-opener';
import { IS_WEB, signOut, webUser } from '@/lib/platform';
import { canEdit } from '@/lib/backend';
import { useIncognito } from '@/lib/incognito.ts';
import { useArrangement } from '@/components/collectionner/home/homeLayout.ts';
import { usePlatform } from '@/hooks/use-platform.ts';
import { useForceOffline } from '@/API/forceOffline.ts';
import {
  invalidateJellyfinCache,
  jellyfinRef,
  navFor,
  type JellyfinNav,
} from '@/API/jellyfinLibrary.ts';
import type { DisplayBook } from '@/interfaces/IDisplayBook.ts';
import { resumeBook, useLastBook } from '@/lib/lastBook.ts';
import MobileBottomNav, {
  type MainAction,
  type MobileSection,
} from './MobileBottomNav.tsx';
import MobileTopBar from './MobileTopBar.tsx';
import ActionSheet, { type SheetAction } from './ActionSheet.tsx';

export type { MobileSection };

interface MobileShellProps {
  section: MobileSection;
  title: string;
  onBack?: () => void;
  onNavigate: (section: Exclude<MobileSection, 'more'>) => void;
  onImport: () => void;
  onAddManual: () => void;
  onOpenBookmarks: () => void;
  onOpenSettings: () => void;
  onOpenDownloaders: () => void;
  onOpenAbout: () => void;
  onOpenSync: () => void;
  onOpenLibraries: () => void;
  onOpenLists: () => void;
  onOpenShelf: (id: string) => void;
  onOpenText: () => void;
  onOpenJellyfin: (nav: JellyfinNav) => void;
  onExtractMissingImages: () => void;
  children: React.ReactNode;
}

/**
 * Phone chrome around the collectionner: top app bar, floating bottom
 * navigation, and the "create" / "more" action sheets that replace the
 * desktop sidebar and its dropdown.
 */
export default function MobileShell({
  section,
  title,
  onBack,
  onNavigate,
  onImport,
  onAddManual,
  onOpenBookmarks,
  onOpenSettings,
  onOpenDownloaders,
  onOpenAbout,
  onOpenSync,
  onOpenLibraries,
  onOpenLists,
  onOpenShelf,
  onOpenText,
  onOpenJellyfin,
  onExtractMissingImages,
  children,
}: MobileShellProps) {
  const { t } = useTranslation();
  const platform = usePlatform();
  const [incognito, setIncognito] = useIncognito();
  const { layout, lists } = useArrangement();
  const [createOpen, setCreateOpen] = React.useState(false);
  const [moreOpen, setMoreOpen] = React.useState(false);
  const [opening, setOpening] = React.useState(false);
  const last = useLastBook();
  const [forceOffline, setForceOffline] = useForceOffline();

  const createActions: SheetAction[] = [
    {
      id: 'import',
      label: t('open_file'),
      description: t('nav_import_hint'),
      icon: FileUp,
      tone: 'accent',
      hidden: IS_WEB,
      onSelect: onImport,
    },
    {
      id: 'manual',
      label: t('add_a_new_manual_book'),
      icon: FilePlus2,
      hidden: !canEdit(null),
      onSelect: onAddManual,
    },
  ];

  const canCreate = createActions.some((action) => !action.hidden);

  const resume = async (book: NonNullable<typeof last>) => {
    setOpening(true);
    try {
      await resumeBook(book);
    } catch {
      // The page of the book says what is wrong, and lets the reader sign in.
      setOpening(false);
      const ref = jellyfinRef(book as DisplayBook);
      if (ref) onOpenJellyfin(navFor(ref, book.title));
    }
  };

  let main: MainAction | undefined;
  if (last)
    main = {
      icon: 'resume',
      label: `${t('nav_resume')}: ${last.title}`,
      busy: opening,
      onPress: () => resume(last),
    };
  else if (canCreate)
    main = {
      icon: 'add',
      label: t('nav_create'),
      onPress: () => setCreateOpen(true),
    };

  const moreActions: SheetAction[] = [
    ...layout.menu
      .flatMap((id) => lists.filter((l) => l.id === id))
      .map((list) => ({
        id: list.id,
        label: list.name,
        icon: list.filter ? Sparkles : ListOrdered,
        onSelect: () => onOpenShelf(list.id),
      })),
    {
      id: 'incognito',
      label: t('incognito'),
      description: t('incognito_hint'),
      icon: VenetianMask,
      toggle: { checked: incognito, onCheckedChange: setIncognito },
    },
    {
      id: 'sync',
      label: t('sync_title'),
      description: t('sync_hint'),
      icon: RefreshCcw,
      tone: 'accent',
      hidden: IS_WEB,
      onSelect: onOpenSync,
    },
    {
      id: 'libraries',
      label: t('libraries'),
      description: t('nav_libraries_hint'),
      icon: LibraryBig,
      onSelect: onOpenLibraries,
    },
    {
      id: 'lists',
      label: t('lists'),
      icon: ListOrdered,
      onSelect: onOpenLists,
    },
    {
      id: 'text',
      label: t('dialogue_search'),
      icon: ScanText,
      onSelect: onOpenText,
    },
    {
      id: 'bookmarks',
      label: t('Bookmark'),
      icon: Bookmark,
      onSelect: onOpenBookmarks,
    },
    {
      id: 'downloaders',
      label: t('downloaders'),
      icon: CloudDownload,
      hidden: !platform.downloaders,
      onSelect: onOpenDownloaders,
    },
    {
      id: 'force-offline',
      label: t('force_offline_mode'),
      description: t('force_offline_mode_hint'),
      icon: CloudOff,
      hidden: IS_WEB,
      toggle: {
        checked: forceOffline,
        onCheckedChange: (checked) => {
          setForceOffline(checked);
          invalidateJellyfinCache();
        },
      },
    },
    {
      id: 'settings',
      label: t('settings'),
      icon: Settings,
      onSelect: onOpenSettings,
    },
    {
      id: 'covers',
      label: t('ExtractMissingImg'),
      icon: ImageIcon,
      hidden: !canEdit(null),
      onSelect: onExtractMissingImages,
    },
    {
      id: 'wiki',
      label: t('wiki'),
      icon: Lightbulb,
      onSelect: () => {
        openUrl('https://github.com/Nytuo/CosmicComics/wiki');
      },
    },
    {
      id: 'about',
      label: t('about'),
      icon: Info,
      onSelect: onOpenAbout,
    },
    {
      id: 'sign-out',
      label: `${t('server_sign_out')} (${webUser()?.name ?? ''})`,
      icon: LogOut,
      hidden: !IS_WEB,
      onSelect: () => {
        signOut();
      },
    },
  ];

  return (
    <div className="min-h-svh">
      <MobileTopBar
        title={title}
        onBack={onBack}
        actions={
          last &&
          canCreate &&
          section === 'home' &&
          !onBack && (
            <button
              type="button"
              aria-label={t('nav_create')}
              onClick={() => setCreateOpen(true)}
              className="-mr-2 flex size-11 items-center justify-center rounded-full transition-colors active:bg-accent"
            >
              <Plus className="size-6" />
            </button>
          )
        }
      />
      <main className="px-4 pt-4 pb-[calc(6.5rem+env(safe-area-inset-bottom))]">
        {children}
      </main>
      <MobileBottomNav
        section={section}
        main={main}
        onNavigate={(next) => {
          if (next === 'more') setMoreOpen(true);
          else onNavigate(next);
        }}
      />
      <ActionSheet
        open={createOpen}
        onOpenChange={setCreateOpen}
        title={t('nav_create')}
        actions={createActions}
      />
      <ActionSheet
        open={moreOpen}
        onOpenChange={setMoreOpen}
        title={t('tools')}
        actions={moreActions}
      />
    </div>
  );
}
