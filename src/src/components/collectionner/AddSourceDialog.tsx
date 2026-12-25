import { useTranslation } from 'react-i18next';
import {
  Cloud,
  FolderOpen,
  FolderPlus,
  HardDrive,
  Network,
  Rss,
  Server,
  Tv,
  type LucideIcon,
} from 'lucide-react';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import type { PlaceKind } from '@/API/OpdsAPI';
import { usePlatform } from '@/hooks/use-platform.ts';

export type Source = 'library' | 'cosmic' | 'jellyfin' | PlaceKind;

interface Choice {
  source: Source;
  icon: LucideIcon;
  title: string;
  hint?: string;
}

/** Every kind of source the library can read from, one click each. */
export function SourceChoices({
  onPick,
}: {
  onPick: (source: Source) => void;
}) {
  const { t } = useTranslation();
  const { mobile, local_import: importOnly } = usePlatform();
  const choices: Choice[] = [
    ...(importOnly
      ? []
      : [
          {
            source: 'library' as const,
            icon: FolderPlus,
            title: t('source_library'),
            hint: t('source_library_hint'),
          },
        ]),
    {
      source: 'cosmic',
      icon: Server,
      title: t('source_cosmic'),
      hint: t('source_cosmic_hint'),
    },
    {
      source: 'jellyfin',
      icon: Tv,
      title: 'Jellyfin',
      hint: t('source_jellyfin_hint'),
    },
    {
      source: 'opds',
      icon: Rss,
      title: t('source_opds'),
      hint: 'Komga, Kavita, Calibre…',
    },
    {
      source: 'smb',
      icon: Network,
      title: t('source_smb'),
      hint: 'SMB / NAS',
    },
    // Phones only let apps into folders through the Files app.
    ...(mobile
      ? []
      : [
          {
            source: 'folder' as const,
            icon: FolderOpen,
            title: t('source_folder'),
            hint: t('source_folder_hint'),
          },
        ]),
    { source: 'dropbox', icon: Cloud, title: 'Dropbox' },
    { source: 'onedrive', icon: HardDrive, title: 'OneDrive' },
  ];

  return (
    <ul className="grid gap-2 sm:grid-cols-2">
      {choices.map(({ source, icon: Icon, title, hint }) => (
        <li key={source}>
          <button
            type="button"
            onClick={() => onPick(source)}
            className="flex h-full w-full items-center gap-3 rounded-lg border p-3 text-left transition-colors hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
          >
            <Icon className="size-5 shrink-0 text-primary" />
            <span className="min-w-0">
              <span className="block font-medium">{title}</span>
              {hint && (
                <span className="block text-sm text-muted-foreground">
                  {hint}
                </span>
              )}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

export default function AddSourceDialog({
  open,
  onClose,
  onPick,
}: {
  open: boolean;
  onClose: () => void;
  onPick: (source: Source) => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-h-[90svh] overflow-y-auto sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{t('source_add_title')}</DialogTitle>
          <DialogDescription>{t('source_add_desc')}</DialogDescription>
        </DialogHeader>
        <SourceChoices onPick={onPick} />
      </DialogContent>
    </Dialog>
  );
}
