import * as React from 'react';
import { useTranslation } from 'react-i18next';
import {
  ArrowUp,
  Folder,
  FolderOpen,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Progress } from '@/components/ui/progress.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import type {
  FolderListing,
  ScanStatus,
  ServerApi,
  ServerLibrary,
} from '@/API/CosmicAPI';

import ScanSettingsForm from './ScanSettingsForm.tsx';

const POLL_MS = 1500;

/** Picks a folder of the server's own disks. */
function FolderPicker({
  api,
  value,
  onChange,
}: {
  api: ServerApi;
  value: string;
  onChange: (path: string) => void;
}) {
  const { t } = useTranslation();
  const [listing, setListing] = React.useState<FolderListing | null>(null);

  const open = (path: string | null) =>
    api
      .browse(path)
      .then((next) => {
        setListing(next);
        if (next.path) onChange(next.path);
      })
      .catch((e) => ToasterHandler(String(e), 'error'));

  return (
    <div className="space-y-2">
      <Label htmlFor="srv-lib-path">{t('server_folder')}</Label>
      <div className="flex gap-2">
        <Input
          id="srv-lib-path"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          placeholder="/libraries/comics"
          required
        />
        <Button
          type="button"
          variant="outline"
          size="icon"
          title={t('browse')}
          aria-label={t('browse')}
          onClick={() => (listing ? setListing(null) : open(value || null))}
        >
          <FolderOpen className="h-4 w-4" />
        </Button>
      </div>
      {listing && (
        <ul className="max-h-48 overflow-y-auto rounded-md border p-1 text-sm">
          {listing.path && (
            <li>
              <button
                type="button"
                className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-muted"
                onClick={() => open(listing.parent)}
              >
                <ArrowUp className="h-4 w-4 shrink-0" />
                {t('server_parent_folder')}
              </button>
            </li>
          )}
          {listing.folders.map((folder) => (
            <li key={folder.path}>
              <button
                type="button"
                className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-muted"
                onClick={() => open(folder.path)}
              >
                <Folder className="h-4 w-4 shrink-0 text-muted-foreground" />
                <span className="truncate">{folder.name}</span>
              </button>
            </li>
          ))}
          {listing.folders.length === 0 && (
            <li className="px-2 py-1.5 text-muted-foreground">
              {t('server_no_subfolder')}
            </li>
          )}
        </ul>
      )}
    </div>
  );
}

interface LibraryForm {
  id: string | null;
  name: string;
  path: string;
  localOnly: boolean;
}

export default function LibrariesPanel({ api }: { api: ServerApi }) {
  const { t } = useTranslation();
  const [libraries, setLibraries] = React.useState<ServerLibrary[]>([]);
  const [status, setStatus] = React.useState<ScanStatus | null>(null);
  const [form, setForm] = React.useState<LibraryForm | null>(null);
  const [removing, setRemoving] = React.useState<string | null>(null);
  const [busy, setBusy] = React.useState(false);

  const refresh = React.useCallback(async () => {
    try {
      const [list, scan] = await Promise.all([
        api.libraries(),
        api.scanStatus(),
      ]);
      setLibraries(list);
      setStatus(scan);
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  }, [api]);

  React.useEffect(() => {
    refresh();
  }, [refresh]);

  const running = status?.running ?? false;
  React.useEffect(() => {
    if (!running) return;
    const timer = window.setInterval(
      () => api.scanStatus().then(setStatus, () => {}),
      POLL_MS
    );
    return () => window.clearInterval(timer);
  }, [api, running]);

  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    try {
      await action();
      await refresh();
      return true;
    } catch (e) {
      ToasterHandler(String(e), 'error');
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function save(event: React.FormEvent) {
    event.preventDefault();
    if (!form) return;
    const { id, name, path, localOnly } = form;
    const saved = await run(() =>
      id
        ? api.updateLibrary(id, name, path, localOnly)
        : api.createLibrary(name, path, localOnly)
    );
    if (saved) setForm(null);
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Button
          variant="outline"
          size="sm"
          disabled={running || busy || libraries.length === 0}
          onClick={() => run(async () => setStatus(await api.scan()))}
        >
          <RefreshCw
            className={'h-4 w-4 mr-2' + (running ? ' animate-spin' : '')}
          />
          {t('scanAll')}
        </Button>
        <Button
          size="sm"
          onClick={() =>
            setForm({ id: null, name: '', path: '', localOnly: false })
          }
        >
          <Plus className="h-4 w-4 mr-2" />
          {t('addScanPath')}
        </Button>
      </div>

      {status && (running || status.finished_at) && (
        <div className="space-y-2 rounded-md border p-3 text-sm">
          {running && (
            <>
              <Progress
                value={status.total ? (status.done * 100) / status.total : 0}
              />
              <p className="truncate text-xs text-muted-foreground">
                {status.done} / {status.total} · {status.current}
              </p>
            </>
          )}
          <p>
            {t('server_scan_result', {
              series: status.added_series,
              books: status.added_books,
              missing: status.missing_books,
            })}
          </p>
          {status.errors.slice(0, 5).map((error) => (
            <p key={error} className="text-xs text-destructive">
              {error}
            </p>
          ))}
        </div>
      )}

      {form && (
        <form onSubmit={save} className="space-y-4 rounded-md border p-4">
          <div className="space-y-2">
            <Label htmlFor="srv-lib-name">{t('nameOfScanPath')}</Label>
            <Input
              id="srv-lib-name"
              value={form.name}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
              required
            />
          </div>
          <FolderPicker
            api={api}
            value={form.path}
            onChange={(path) => setForm((f) => f && { ...f, path })}
          />
          <div className="flex items-center justify-between gap-4">
            <div>
              <Label htmlFor="srv-lib-local">{t('forceLocalOnly')}</Label>
              <p className="text-xs text-muted-foreground">
                {t('forceLocalOnlyDescription')}
              </p>
            </div>
            <Switch
              id="srv-lib-local"
              checked={form.localOnly}
              onCheckedChange={(localOnly) => setForm({ ...form, localOnly })}
            />
          </div>
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              onClick={() => setForm(null)}
            >
              {t('cancel')}
            </Button>
            <Button type="submit" disabled={busy}>
              {form.id ? t('save') : t('add')}
            </Button>
          </div>
        </form>
      )}

      {libraries.length === 0 && !form && (
        <p className="py-6 text-center text-sm text-muted-foreground">
          {t('server_no_libraries')}
        </p>
      )}
      <ScanSettingsForm api={api} />

      <ul className="divide-y rounded-md border empty:hidden">
        {libraries.map((library) => (
          <li key={library.id} className="space-y-2 p-3">
            <div className="flex items-center gap-2">
              <Folder className="h-4 w-4 shrink-0 text-muted-foreground" />
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium">{library.name}</p>
                <p className="truncate text-xs text-muted-foreground">
                  {library.folder}
                </p>
              </div>
              <Button
                variant="ghost"
                size="icon"
                className="h-8 w-8"
                title={t('EDIT')}
                aria-label={`${t('EDIT')} ${library.name}`}
                onClick={() =>
                  setForm({
                    id: library.id,
                    name: library.name,
                    path: library.folder ?? '',
                    localOnly: library.local_only,
                  })
                }
              >
                <Pencil className="h-4 w-4" />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                className="h-8 w-8 text-destructive hover:text-destructive"
                title={t('DELETE')}
                aria-label={`${t('DELETE')} ${library.name}`}
                onClick={() => setRemoving(library.id)}
              >
                <Trash2 className="h-4 w-4" />
              </Button>
            </div>
            {removing === library.id && (
              <div className="flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2 text-sm">
                <span className="flex-1">{t('server_library_remove')}</span>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => setRemoving(null)}
                >
                  {t('cancel')}
                </Button>
                <Button
                  size="sm"
                  variant="destructive"
                  disabled={busy}
                  onClick={async () => {
                    await run(() => api.deleteLibrary(library.id));
                    setRemoving(null);
                  }}
                >
                  {t('DELETE')}
                </Button>
              </div>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}
