import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Check, Download, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as CosmicAPI from '@/API/CosmicAPI';
import * as TauriAPI from '@/API/TauriAPI';
import { serverOf } from '@/lib/backend';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { formatBytes } from '../stats/format.ts';

interface Props {
  item: DisplayBook | DisplaySeries;
  isBook: boolean;
}

/** Keeps a server's book, or every book of a series, on the device. */
export default function OfflineButton({ item, isBook }: Props) {
  const server = serverOf(item.id);
  if (!server) return null;
  return (
    <KeepButton key={item.id} server={server} id={item.id} isBook={isBook} />
  );
}

function KeepButton({
  server,
  id,
  isBook,
}: {
  server: string;
  id: string;
  isBook: boolean;
}) {
  const { t } = useTranslation();
  const [kept, setKept] = React.useState<CosmicAPI.KeptBook[]>([]);
  const [progress, setProgress] =
    React.useState<CosmicAPI.OfflineProgress | null>(null);
  const [busy, setBusy] = React.useState(false);

  const refresh = React.useCallback(async () => {
    const all = await CosmicAPI.listOffline().catch(() => []);
    setKept(
      all.filter(({ book }) => (isBook ? book.id : book.series_id) === id)
    );
  }, [id, isBook]);

  React.useEffect(() => {
    refresh();
  }, [refresh]);

  async function run(action: () => Promise<string>) {
    setBusy(true);
    try {
      ToasterHandler(await action(), 'success');
    } catch (e) {
      ToasterHandler(`${t('jellyfin_offline_failed')}: ${String(e)}`, 'error');
    } finally {
      setBusy(false);
      setProgress(null);
      refresh();
    }
  }

  const download = () =>
    run(async () => {
      let ids = [id];
      if (!isBook) {
        const have = new Set(kept.map((k) => k.book.id));
        const books = await TauriAPI.getBooksBySeries(id);
        ids = books.filter((b) => b.path && !have.has(b.id)).map((b) => b.id);
      }
      await CosmicAPI.downloadOffline(server, ids, id, setProgress);
      return t('jellyfin_offline_done', { count: ids.length });
    });

  const remove = () =>
    run(async () => {
      await CosmicAPI.removeOffline(
        server,
        kept.map((k) => k.book.id)
      );
      return t('jellyfin_offline_removed');
    });

  if (busy) {
    const percent = progress?.total
      ? `${Math.round((progress.done * 100) / progress.total)}%`
      : '';
    const position =
      progress && progress.count > 1
        ? `${progress.index + 1}/${progress.count}`
        : '';
    return (
      <Button variant="outline" size="sm" disabled className="gap-1.5">
        <Spinner />
        <span className="tabular-nums">
          {[position, percent].filter(Boolean).join(' · ')}
        </span>
      </Button>
    );
  }

  if (kept.length === 0) {
    return (
      <Button
        variant="outline"
        size="sm"
        className="gap-1.5"
        onClick={download}
      >
        <Download className="h-4 w-4" />
        {t(isBook ? 'jellyfin_offline_download' : 'offline_download_series')}
      </Button>
    );
  }

  const size = formatBytes(kept.reduce((sum, k) => sum + k.size, 0));
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <Button
        variant="outline"
        size="sm"
        className="gap-1.5"
        onClick={remove}
        title={t('jellyfin_offline_remove')}
      >
        <Check className="h-4 w-4 text-green-500" />
        {isBook
          ? t('jellyfin_offline_kept', { size })
          : t('jellyfin_offline_kept_count', { count: kept.length, size })}
        <Trash2 className="h-3.5 w-3.5 opacity-60" />
      </Button>
      {!isBook && (
        <Button
          variant="ghost"
          size="sm"
          onClick={download}
          title={t('jellyfin_offline_update')}
          aria-label={t('jellyfin_offline_update')}
        >
          <Download className="h-4 w-4" />
        </Button>
      )}
    </div>
  );
}
