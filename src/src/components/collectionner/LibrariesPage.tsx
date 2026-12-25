import * as React from 'react';
import { useTranslation } from 'react-i18next';
import * as TauriAPI from '@/API/TauriAPI';
import { ToasterHandler } from '../common/ToasterHandler.tsx';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import { Badge } from '@/components/ui/badge.tsx';
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card.tsx';
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import {
  BookOpen,
  Folder,
  FolderOpen,
  Library,
  Pencil,
  Plus,
  RefreshCw,
  Settings2,
  Trash2,
} from 'lucide-react';
import { open } from '@tauri-apps/plugin-dialog';
import type { DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { usePlatform } from '@/hooks/use-platform.ts';
import CosmicServersSection from './server/CosmicServersSection.tsx';
import ServerManageDialog from './server/ServerManageDialog.tsx';
import OpdsSection from './opds/OpdsSection.tsx';
import AddSourceDialog, {
  SourceChoices,
  type Source,
} from './AddSourceDialog.tsx';
import type { OpdsCatalog } from '@/API/OpdsAPI';
import { IS_WEB, webServerName, webUser } from '@/lib/platform';
import JellyfinServersSection from './jellyfin/JellyfinServersSection.tsx';

interface ScanPath {
  id: string;
  name: string;
  path: string;
  local_only: boolean;
}

function isUnderScanPath(seriesPath: string, scanPath: string): boolean {
  const normalize = (p: string) => p.replace(/\\/g, '/').replace(/\/+$/, '');
  const s = normalize(seriesPath);
  const root = normalize(scanPath);
  return s === root || s.startsWith(root + '/');
}

export default function LibrariesPage({
  onOpenOpds,
}: {
  onOpenOpds: (catalog: OpdsCatalog) => void;
}) {
  const { t } = useTranslation();
  const { local_import: importOnly } = usePlatform();
  // Folders of a server are managed in its own dialog.
  const readOnly = importOnly || IS_WEB;
  const user = webUser();
  const [manageOpen, setManageOpen] = React.useState(false);
  const [scanPaths, setScanPaths] = React.useState<ScanPath[]>([]);
  const [allSeries, setAllSeries] = React.useState<DisplaySeries[]>([]);
  const [isLoading, setIsLoading] = React.useState(true);

  const [dialogOpen, setDialogOpen] = React.useState(false);
  const [dialogMode, setDialogMode] = React.useState<'add' | 'edit'>('add');
  const [editingId, setEditingId] = React.useState<string | null>(null);
  const [formName, setFormName] = React.useState('');
  const [formPath, setFormPath] = React.useState('');
  const [formLocalOnly, setFormLocalOnly] = React.useState(false);
  const [isSaving, setIsSaving] = React.useState(false);
  const [isScanning, setIsScanning] = React.useState(false);

  const handleScanAll = async () => {
    setIsScanning(true);
    try {
      const result = (await TauriAPI.scanAllLibraries()) as any;
      ToasterHandler(
        t('scanCompleted') +
          ': ' +
          (result?.total_series ?? 0) +
          ' ' +
          t('series'),
        'success'
      );
      window.location.reload();
    } catch (error) {
      ToasterHandler(t('scanFailed'), 'error');
      console.error(error);
    } finally {
      setIsScanning(false);
    }
  };

  const loadScanPaths = React.useCallback(async () => {
    setIsLoading(true);
    try {
      const [paths, series] = await Promise.all([
        TauriAPI.getAllScanPaths(),
        TauriAPI.getAllSeries(),
      ]);
      setScanPaths(paths as ScanPath[]);
      setAllSeries(series);
    } catch (error) {
      console.error('Failed to load scan paths:', error);
      ToasterHandler(t('error'), 'error');
    }
    setIsLoading(false);
  }, [t]);

  React.useEffect(() => {
    loadScanPaths();
  }, [loadScanPaths]);

  const libraryStats = React.useMemo(() => {
    const stats = new Map<string, { seriesCount: number; bookCount: number }>();
    for (const sp of scanPaths) {
      const seriesInLibrary = allSeries.filter((s) =>
        isUnderScanPath(s.path, sp.path)
      );
      stats.set(sp.id, {
        seriesCount: seriesInLibrary.length,
        bookCount: seriesInLibrary.reduce((sum, s) => sum + s.book_count, 0),
      });
    }
    return stats;
  }, [scanPaths, allSeries]);

  // 'choose' is the list of sources, then the form of the one picked.
  const [adding, setAdding] = React.useState<Source | 'choose' | null>(null);
  const stopAdding = React.useCallback(() => setAdding(null), []);
  const [counts, setCounts] = React.useState<Record<string, number>>({});
  const count = React.useCallback(
    (key: string, value: number) =>
      setCounts((all) => (all[key] === value ? all : { ...all, [key]: value })),
    []
  );
  const countCosmic = React.useCallback(
    (n: number) => count('cosmic', n),
    [count]
  );
  const countJellyfin = React.useCallback(
    (n: number) => count('jellyfin', n),
    [count]
  );
  const countPlaces = React.useCallback(
    (n: number) => count('places', n),
    [count]
  );
  const nothingYet =
    !user &&
    !isLoading &&
    scanPaths.length === 0 &&
    counts.cosmic === 0 &&
    counts.jellyfin === 0 &&
    counts.places === 0;

  const pick = (source: Source) => {
    if (source === 'library') {
      setAdding(null);
      openAddDialog();
    } else setAdding(source);
  };

  const openAddDialog = () => {
    setDialogMode('add');
    setEditingId(null);
    setFormName('');
    setFormPath('');
    setFormLocalOnly(false);
    setDialogOpen(true);
  };

  const openEditDialog = (sp: ScanPath) => {
    setDialogMode('edit');
    setEditingId(sp.id);
    setFormName(sp.name);
    setFormPath(sp.path);
    setFormLocalOnly(sp.local_only);
    setDialogOpen(true);
  };

  const handleBrowseDirectory = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: t('locationOnServer'),
      });
      if (selected) {
        setFormPath(selected);
      }
    } catch (error) {
      console.error('Error selecting directory:', error);
    }
  };

  const handleSave = async () => {
    if (!formName.trim() || !formPath.trim()) {
      ToasterHandler(t('error'), 'error');
      return;
    }

    setIsSaving(true);
    try {
      if (dialogMode === 'add') {
        await TauriAPI.createScanPath(formName, formPath, formLocalOnly);
        ToasterHandler(t('scanPathAdded'), 'success');
      } else if (editingId) {
        await TauriAPI.updateScanPath(
          editingId,
          formName,
          formPath,
          formLocalOnly
        );
        ToasterHandler(t('scanPathUpdated'), 'success');
      }
      setDialogOpen(false);
      await loadScanPaths();
    } catch (error) {
      ToasterHandler(String(error), 'error');
    }
    setIsSaving(false);
  };

  const handleDelete = async (id: string) => {
    try {
      await TauriAPI.deleteScanPath(id);
      ToasterHandler(t('scanPathDeleted'), 'success');
      await loadScanPaths();
    } catch (error) {
      ToasterHandler(String(error), 'error');
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-2xl font-bold tracking-tight">
            {t('libraries')}
          </h2>
          <p className="text-muted-foreground">
            {importOnly
              ? t('libraries_mobile_hint')
              : t('librariesDescription')}
          </p>
        </div>
        <div className="flex gap-2">
          {user ? (
            <Button onClick={() => setManageOpen(true)}>
              <Settings2 className="h-4 w-4 mr-2" />
              {user.role === 'admin' ? t('server_manage') : t('server_account')}
            </Button>
          ) : (
            scanPaths.length > 0 && (
              <Button
                variant="outline"
                onClick={handleScanAll}
                disabled={isScanning}
              >
                <RefreshCw
                  className={
                    'h-4 w-4 mr-2' + (isScanning ? ' animate-spin' : '')
                  }
                />
                {isScanning ? t('loading') + '...' : t('scanAll')}
              </Button>
            )
          )}
          {!user && !nothingYet && (
            <Button onClick={() => setAdding('choose')}>
              <Plus className="h-4 w-4 mr-2" />
              {t('source_add')}
            </Button>
          )}
        </div>
      </div>

      {isLoading ? (
        <p className="text-muted-foreground">{t('loading')}...</p>
      ) : nothingYet ? (
        <div className="max-w-3xl space-y-3">
          <p className="font-medium">{t('source_add_title')}</p>
          <SourceChoices onPick={pick} />
        </div>
      ) : scanPaths.length === 0 ? (
        user && (
          <Card>
            <CardContent className="flex flex-col items-center justify-center py-12">
              <Folder className="h-12 w-12 text-muted-foreground mb-4" />
              <p className="text-muted-foreground text-center">
                {t('no-libraries-configured-yet')}
              </p>
            </CardContent>
          </Card>
        )
      ) : (
        <div className="grid gap-4 xl:grid-cols-2 2xl:grid-cols-3">
          {scanPaths.map((sp) => (
            <Card key={sp.id}>
              <CardHeader className="pb-3">
                <div className="flex items-start justify-between gap-2 flex-wrap">
                  <div className="flex items-center gap-2 min-w-0">
                    <Folder className="h-5 w-5 text-muted-foreground shrink-0" />
                    <CardTitle className="text-base truncate">
                      {sp.name}
                    </CardTitle>
                    {sp.local_only && (
                      <Badge variant="secondary" className="shrink-0">
                        {t('forceLocalOnly')}
                      </Badge>
                    )}
                  </div>
                  <div className="flex gap-1 shrink-0">
                    {!readOnly && (
                      <Button
                        variant="ghost"
                        size="icon"
                        className="h-8 w-8"
                        onClick={() => openEditDialog(sp)}
                        title={t('EDIT')}
                      >
                        <Pencil className="h-4 w-4" />
                      </Button>
                    )}
                    {!IS_WEB && (
                      <Button
                        variant="ghost"
                        size="icon"
                        className="h-8 w-8 text-destructive hover:text-destructive"
                        onClick={() => handleDelete(sp.id)}
                        title={t('DELETE')}
                      >
                        <Trash2 className="h-4 w-4" />
                      </Button>
                    )}
                  </div>
                </div>
              </CardHeader>
              <CardContent className="space-y-2">
                {!readOnly && (
                  <CardDescription className="truncate" title={sp.path}>
                    {sp.path}
                  </CardDescription>
                )}
                <div className="flex items-center gap-3 text-sm text-muted-foreground">
                  <span className="flex items-center gap-1">
                    <Library className="h-3.5 w-3.5" />
                    {libraryStats.get(sp.id)?.seriesCount ?? 0} {t('series')}
                  </span>
                  <span className="flex items-center gap-1">
                    <BookOpen className="h-3.5 w-3.5" />
                    {libraryStats.get(sp.id)?.bookCount ?? 0} {t('books')}
                  </span>
                </div>
              </CardContent>
            </Card>
          ))}
        </div>
      )}

      {user ? (
        manageOpen && (
          <ServerManageDialog
            serverId={null}
            serverName={webServerName()}
            serverUrl={window.location.origin}
            user={user}
            onClose={() => {
              setManageOpen(false);
              loadScanPaths();
            }}
          />
        )
      ) : (
        <>
          <CosmicServersSection
            adding={adding === 'cosmic'}
            onAddClose={stopAdding}
            onCount={countCosmic}
          />
          <JellyfinServersSection
            adding={adding === 'jellyfin'}
            onAddClose={stopAdding}
            onCount={countJellyfin}
          />
          <OpdsSection
            onOpen={onOpenOpds}
            adding={
              adding === 'opds' ||
              adding === 'smb' ||
              adding === 'folder' ||
              adding === 'dropbox' ||
              adding === 'onedrive'
                ? adding
                : null
            }
            onAddClose={stopAdding}
            onCount={countPlaces}
          />
          <AddSourceDialog
            open={adding === 'choose'}
            onClose={stopAdding}
            onPick={pick}
          />
        </>
      )}

      <Dialog
        open={dialogOpen}
        onOpenChange={(isOpen) => {
          if (!isOpen) setDialogOpen(false);
        }}
      >
        <DialogContent className="sm:max-w-125">
          <DialogHeader>
            <DialogTitle>
              {dialogMode === 'add' ? t('addScanPath') : t('modifyScanPath')}
            </DialogTitle>
          </DialogHeader>
          <div className="space-y-4 py-4">
            <div className="space-y-2">
              <Label htmlFor="lib-name">{t('nameOfScanPath')}</Label>
              <Input
                id="lib-name"
                value={formName}
                onChange={(e) => setFormName(e.target.value)}
                placeholder={t('nameOfScanPath')}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="lib-path">{t('locationOnServer')}</Label>
              <div className="flex gap-2">
                <Input
                  id="lib-path"
                  value={formPath}
                  onChange={(e) => setFormPath(e.target.value)}
                  placeholder={t('locationOnServer') || '/path/to/library'}
                />
                <Button
                  type="button"
                  variant="outline"
                  size="icon"
                  onClick={handleBrowseDirectory}
                  title={t('browse')}
                >
                  <FolderOpen className="h-4 w-4" />
                </Button>
              </div>
            </div>
            <div className="flex items-center justify-between gap-4 rounded-lg border p-3">
              <div className="space-y-0.5">
                <Label htmlFor="lib-local-only">{t('forceLocalOnly')}</Label>
                <p className="text-sm text-muted-foreground">
                  {t('forceLocalOnlyDescription')}
                </p>
              </div>
              <Switch
                id="lib-local-only"
                checked={formLocalOnly}
                onCheckedChange={(checked) => setFormLocalOnly(checked)}
              />
            </div>
          </div>
          <DialogFooter>
            <Button variant="outline" onClick={() => setDialogOpen(false)}>
              {t('cancel')}
            </Button>
            <Button
              onClick={handleSave}
              disabled={isSaving || !formName.trim() || !formPath.trim()}
            >
              {isSaving
                ? t('loading') + '...'
                : dialogMode === 'add'
                  ? t('add')
                  : t('save')}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
