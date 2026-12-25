import * as React from 'react';
import { useTranslation } from 'react-i18next';
import {
  Archive,
  Download,
  FileUp,
  History,
  Loader2,
  Trash2,
} from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import {
  importBackup,
  saveBackupAs,
  type Backup,
  type CareApi,
} from '@/API/CareAPI';
import { formatBytes } from '../stats/format.ts';
import Confirm from './Confirm.tsx';

/** The backups of a library: making, keeping and putting back. */
export default function BackupPanel({
  api,
  local,
}: {
  api: CareApi;
  /** The library of this device, rather than a server's. */
  local: boolean;
}) {
  const { t, i18n } = useTranslation();
  const [backups, setBackups] = React.useState<Backup[]>([]);
  const [busy, setBusy] = React.useState(false);
  const [restoring, setRestoring] = React.useState<Backup | null>(null);
  const [deleting, setDeleting] = React.useState<Backup | null>(null);
  const file = React.useRef<HTMLInputElement>(null);

  const refresh = React.useCallback(
    () => api.backups().then(setBackups),
    [api]
  );
  React.useEffect(() => {
    refresh().catch((e) => ToasterHandler(String(e), 'error'));
  }, [refresh]);

  const run = async (work: () => Promise<unknown>, said?: string) => {
    setBusy(true);
    try {
      if ((await work()) !== false && said) ToasterHandler(said, 'success');
      await refresh();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
      if (file.current) file.current.value = '';
    }
  };

  const restore = async (
    backup: Backup,
    replace: boolean,
    folders: Record<string, string>
  ) => {
    setRestoring(null);
    const moved = Object.entries(folders)
      .filter(([from, to]) => to.trim() && to.trim() !== from)
      .map(([from, to]) => ({ from, to: to.trim() }));
    setBusy(true);
    try {
      await api.restore(backup.name, replace, moved);
      // Every screen shows the library of before.
      window.location.reload();
    } catch (e) {
      ToasterHandler(String(e), 'error');
      setBusy(false);
    }
  };

  return (
    <section className="space-y-4">
      <div className="space-y-1">
        <h3 className="text-base font-semibold">{t('backup_title')}</h3>
        <p className="text-sm text-muted-foreground">
          {t(local ? 'backup_hint' : 'backup_hint_server')}
        </p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          disabled={busy}
          onClick={() => run(api.backup, t('backup_made'))}
        >
          {busy ? (
            <Loader2 className="size-4 animate-spin" />
          ) : (
            <Archive className="size-4" />
          )}
          {t('backup_create')}
        </Button>
        {local && (
          <>
            <input
              ref={file}
              type="file"
              hidden
              onChange={(e) => {
                const chosen = e.target.files?.[0];
                if (chosen) {
                  run(async () => setRestoring(await importBackup(chosen)));
                }
              }}
            />
            <Button
              size="sm"
              variant="outline"
              disabled={busy}
              onClick={() => file.current?.click()}
            >
              <FileUp className="size-4" />
              {t('backup_import')}
            </Button>
          </>
        )}
      </div>
      {backups.length > 0 && (
        <ul className="divide-y rounded-xl border">
          {backups.map((backup) => {
            const date = new Date(backup.made_at).toLocaleString(i18n.language);
            return (
              <li
                key={backup.name}
                className="flex flex-wrap items-center gap-x-3 gap-y-2 p-3"
              >
                <div className="min-w-48 flex-1">
                  <p className="text-sm font-medium">{date}</p>
                  <p className="text-xs text-muted-foreground">
                    {backup.name.startsWith('before-restore') &&
                      `${t('backup_before')} · `}
                    {t('backup_holds', {
                      series: backup.counts.series ?? 0,
                      books: backup.counts.book ?? 0,
                    })}{' '}
                    · {formatBytes(backup.size)}
                  </p>
                </div>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy}
                  onClick={() => setRestoring(backup)}
                >
                  <History className="size-4" />
                  {t('backup_restore')}
                </Button>
                {local && (
                  <Button
                    size="icon"
                    variant="ghost"
                    disabled={busy}
                    title={t('backup_save_as')}
                    aria-label={`${t('backup_save_as')}: ${date}`}
                    onClick={() =>
                      run(() => saveBackupAs(backup.name), t('backup_saved'))
                    }
                  >
                    <Download className="size-4" />
                  </Button>
                )}
                <Button
                  size="icon"
                  variant="ghost"
                  disabled={busy}
                  title={t('DELETE')}
                  aria-label={`${t('DELETE')}: ${date}`}
                  onClick={() => setDeleting(backup)}
                >
                  <Trash2 className="size-4" />
                </Button>
              </li>
            );
          })}
        </ul>
      )}
      {deleting && (
        <Confirm
          title={t('backup_delete_title')}
          description={new Date(deleting.made_at).toLocaleString(i18n.language)}
          action={t('DELETE')}
          onClose={() => setDeleting(null)}
          onConfirm={() => run(() => api.deleteBackup(deleting.name))}
        />
      )}
      {restoring && (
        <Restore
          key={restoring.name}
          backup={restoring}
          local={local}
          onClose={() => setRestoring(null)}
          onRestore={(replace, folders) => restore(restoring, replace, folders)}
        />
      )}
    </section>
  );
}

function Restore({
  backup,
  local,
  onClose,
  onRestore,
}: {
  backup: Backup;
  local: boolean;
  onClose: () => void;
  onRestore: (replace: boolean, folders: Record<string, string>) => void;
}) {
  const { t } = useTranslation();
  const id = React.useId();
  const [replace, setReplace] = React.useState(true);
  const [folders, setFolders] = React.useState(() =>
    Object.fromEntries(backup.folders.map((f) => [f, f]))
  );
  const choices = local ? [true, false] : [true];
  return (
    <Confirm
      title={t('backup_restore_title')}
      description={t('backup_restore_hint')}
      action={t('backup_restore')}
      onClose={onClose}
      onConfirm={() => onRestore(replace, folders)}
    >
      <div className="space-y-4">
        {choices.length > 1 && (
          <fieldset className="space-y-2">
            {choices.map((choice) => (
              <label
                key={String(choice)}
                className="flex cursor-pointer items-start gap-3 rounded-lg border p-3 text-sm"
              >
                <input
                  type="radio"
                  name={id}
                  className="mt-1"
                  checked={replace === choice}
                  onChange={() => setReplace(choice)}
                />
                <span>
                  <span className="block font-medium">
                    {t(choice ? 'backup_replace' : 'backup_merge')}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {t(choice ? 'backup_replace_hint' : 'backup_merge_hint')}
                  </span>
                </span>
              </label>
            ))}
          </fieldset>
        )}
        {backup.folders.length > 0 && (
          <details className="text-sm">
            <summary className="cursor-pointer font-medium">
              {t('backup_folders')}
            </summary>
            <div className="mt-3 space-y-3">
              {backup.folders.map((folder, index) => (
                <div key={folder} className="space-y-1">
                  <Label htmlFor={`${id}-${index}`} className="text-xs">
                    {folder}
                  </Label>
                  <Input
                    id={`${id}-${index}`}
                    value={folders[folder]}
                    onChange={(e) =>
                      setFolders({ ...folders, [folder]: e.target.value })
                    }
                  />
                </div>
              ))}
            </div>
          </details>
        )}
      </div>
    </Confirm>
  );
}
