import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { BookCheck, ExternalLink, Search } from 'lucide-react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { Button } from '@/components/ui/button.tsx';
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { Input } from '@/components/ui/input.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import { serverApi } from '@/API/CosmicAPI';
import {
  serviceName,
  type TrackerApi,
  type TrackerLink,
  type TrackerMatch,
} from '@/API/TrackerAPI';
import type { DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { serverOf } from '@/lib/backend';

/** What a series is on each service the reader connected. */
export default function TrackingCard({ series }: { series: DisplaySeries }) {
  const { t } = useTranslation();
  const [links, setLinks] = React.useState<TrackerLink[]>([]);
  const [choosing, setChoosing] = React.useState<TrackerLink | null>(null);
  const known = series.id.startsWith('series:');
  const server = serverOf(series.id);
  const api = React.useMemo(() => serverApi(server).tracker, [server]);

  const refresh = React.useCallback(
    () =>
      api.links(series.id).then(
        (all) => setLinks(all ?? []),
        () => setLinks([])
      ),
    [api, series.id]
  );
  React.useEffect(() => {
    if (known) refresh();
  }, [known, refresh]);

  if (!known || links.length === 0) return null;
  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <BookCheck className="h-4 w-4" />
          {t('tracker_title')}
        </CardTitle>
      </CardHeader>
      <CardContent>
        <ul className="divide-y">
          {links.map((link) => (
            <li
              key={link.service}
              className="flex items-center gap-2 py-2 text-sm"
            >
              <span className="w-28 shrink-0 font-medium">
                {serviceName(link.service)}
              </span>
              <span className="min-w-0 flex-1 truncate text-muted-foreground">
                {link.media
                  ? link.title
                  : t(
                      link.automatic ? 'tracker_automatic' : 'tracker_not_here'
                    )}
              </span>
              {link.page && (
                <Button
                  size="icon"
                  variant="ghost"
                  aria-label={`${t('tracker_page')}: ${serviceName(link.service)}`}
                  title={t('tracker_page')}
                  onClick={() => openUrl(link.page!).catch(() => {})}
                >
                  <ExternalLink className="size-4" />
                </Button>
              )}
              <Button
                size="sm"
                variant="outline"
                onClick={() => setChoosing(link)}
              >
                {t('tracker_choose')}
              </Button>
            </li>
          ))}
        </ul>
      </CardContent>
      {choosing && (
        <Choose
          api={api}
          link={choosing}
          title={series.title}
          onClose={() => setChoosing(null)}
          onChoose={async (found) => {
            try {
              await api.link(series.id, choosing.service, found);
              setChoosing(null);
              await refresh();
            } catch (e) {
              ToasterHandler(String(e), 'error');
            }
          }}
        />
      )}
    </Card>
  );
}

function Choose({
  api,
  link,
  title,
  onClose,
  onChoose,
}: {
  api: TrackerApi;
  link: TrackerLink;
  title: string;
  onClose: () => void;
  onChoose: (found: TrackerMatch | null) => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = React.useState(title);
  const [found, setFound] = React.useState<TrackerMatch[] | null>(null);
  const [busy, setBusy] = React.useState(false);

  const search = async (event: React.FormEvent) => {
    event.preventDefault();
    setBusy(true);
    try {
      setFound(await api.search(link.service, query));
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{serviceName(link.service)}</DialogTitle>
          <DialogDescription>{t('tracker_choose_hint')}</DialogDescription>
        </DialogHeader>
        <form onSubmit={search} className="flex gap-2">
          <Input
            type="search"
            value={query}
            aria-label={t('tracker_choose')}
            onChange={(e) => setQuery(e.target.value)}
          />
          <Button
            type="submit"
            size="icon"
            aria-label={t('search')}
            disabled={busy || !query.trim()}
          >
            <Search className="size-4" />
          </Button>
        </form>
        {found && (
          <ul className="max-h-72 space-y-1 overflow-y-auto">
            {found.map((match) => (
              <li key={match.id}>
                <Button
                  variant="ghost"
                  className="h-auto w-full justify-start py-2 text-left whitespace-normal"
                  onClick={() => onChoose(match)}
                >
                  {match.title}
                </Button>
              </li>
            ))}
            {found.length === 0 && (
              <li className="py-4 text-center text-sm text-muted-foreground">
                {t('nothingHere')}
              </li>
            )}
          </ul>
        )}
        <Button variant="outline" onClick={() => onChoose(null)}>
          {t('tracker_never')}
        </Button>
      </DialogContent>
    </Dialog>
  );
}
