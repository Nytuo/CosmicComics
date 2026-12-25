import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Link2, Plus, X } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import {
  Card,
  CardAction,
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
import { Label } from '@/components/ui/label.tsx';
import { NativeSelect } from '@/components/ui/native-select.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as TauriAPI from '@/API/TauriAPI';
import type { DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { canEdit, serverOf } from '@/lib/backend';
import {
  LINK_KINDS,
  linkSeries,
  linksOf,
  unlinkSeries,
  type LinkKind,
} from '@/lib/seriesLinks.ts';
import { resolveImageUrl } from '@/utils/imageUrl.ts';

const MAX_SHOWN = 30;

/** Sequels, spin-offs and the like that are in the library too. */
export default function RelatedSeries({
  series,
  onOpen,
  onChanged,
}: {
  series: DisplaySeries;
  onOpen: (series: DisplaySeries) => void;
  onChanged: () => void | Promise<void>;
}) {
  const { t } = useTranslation();
  const [library, setLibrary] = React.useState<DisplaySeries[]>([]);
  const [adding, setAdding] = React.useState(false);
  const editable = canEdit(series.id) && series.id.startsWith('series:');

  React.useEffect(() => {
    let alive = true;
    TauriAPI.getAllSeries().then(
      (all) => alive && setLibrary(all),
      () => {}
    );
    return () => {
      alive = false;
    };
  }, []);

  const links = React.useMemo(
    () => linksOf(series, library),
    [series, library]
  );
  if (links.length === 0 && !editable) return null;

  const attempt = async (action: () => Promise<void>) => {
    try {
      await action();
      await onChanged();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  };

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <Link2 className="h-4 w-4" />
          {t('related_series')}
        </CardTitle>
        {editable && (
          <CardAction>
            <Button
              variant="outline"
              size="sm"
              className="gap-1.5"
              onClick={() => setAdding(true)}
            >
              <Plus className="size-3.5" />
              {t('add')}
            </Button>
          </CardAction>
        )}
      </CardHeader>
      <CardContent>
        {links.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t('related_series_hint')}
          </p>
        ) : (
          <ul className="flex gap-3 overflow-x-auto pb-2">
            {links.map(({ series: other, kind, automatic }) => (
              <li key={other.id} className="relative w-28 shrink-0">
                <button
                  type="button"
                  onClick={() => onOpen(other)}
                  className="block w-full text-left"
                >
                  <img
                    src={resolveImageUrl(other.cover_url)}
                    alt=""
                    loading="lazy"
                    className="aspect-2/3 w-full rounded-lg bg-muted object-cover"
                  />
                  <span className="mt-1.5 block text-xs text-secondary">
                    {t(`link_${kind}`)}
                  </span>
                  <span className="line-clamp-2 text-xs font-medium">
                    {other.title}
                  </span>
                </button>
                {editable && !automatic && (
                  <button
                    type="button"
                    title={t('link_remove')}
                    aria-label={`${t('link_remove')}: ${other.title}`}
                    onClick={() =>
                      attempt(() => unlinkSeries(series.id, other.id))
                    }
                    className="absolute top-1 right-1 flex size-7 items-center justify-center rounded-full bg-black/70 text-white"
                  >
                    <X className="size-3.5" />
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}
      </CardContent>
      {adding && (
        <AddLink
          series={series}
          choices={library.filter(
            (other) =>
              other.id !== series.id &&
              serverOf(other.id) === serverOf(series.id) &&
              links.every((l) => l.automatic || l.series.id !== other.id)
          )}
          onClose={() => setAdding(false)}
          onAdd={(other, kind) => {
            setAdding(false);
            attempt(() => linkSeries(series.id, other.id, kind));
          }}
        />
      )}
    </Card>
  );
}

function AddLink({
  series,
  choices,
  onClose,
  onAdd,
}: {
  series: DisplaySeries;
  choices: DisplaySeries[];
  onClose: () => void;
  onAdd: (other: DisplaySeries, kind: LinkKind) => void;
}) {
  const { t } = useTranslation();
  const id = React.useId();
  const [kind, setKind] = React.useState<LinkKind>('sequel');
  const [query, setQuery] = React.useState('');
  const words = query.toLowerCase().trim();
  const found = choices
    .filter((s) => s.title.toLowerCase().includes(words))
    .slice(0, MAX_SHOWN);

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:w-md">
        <DialogHeader>
          <DialogTitle>{t('related_series')}</DialogTitle>
          <DialogDescription className="truncate">
            {series.title}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-2">
          <Label htmlFor={id}>{t('link_kind')}</Label>
          <NativeSelect
            id={id}
            value={kind}
            onChange={(e) => setKind(e.target.value as LinkKind)}
          >
            {LINK_KINDS.map((k) => (
              <option key={k} value={k}>
                {t(`link_${k}`)}
              </option>
            ))}
          </NativeSelect>
        </div>
        <Input
          autoFocus
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t('searchInLibrary')}
          aria-label={t('searchInLibrary')}
        />
        <ul className="max-h-72 space-y-1 overflow-y-auto">
          {found.map((other) => (
            <li key={other.id}>
              <button
                type="button"
                onClick={() => onAdd(other, kind)}
                className="flex w-full items-center gap-3 rounded-md p-1.5 text-left text-sm hover:bg-muted"
              >
                <img
                  src={resolveImageUrl(other.cover_url)}
                  alt=""
                  loading="lazy"
                  className="h-12 w-8 rounded bg-muted object-cover"
                />
                <span className="line-clamp-2">{other.title}</span>
              </button>
            </li>
          ))}
          {found.length === 0 && (
            <li className="py-4 text-center text-sm text-muted-foreground">
              {t('nothingHere')}
            </li>
          )}
        </ul>
      </DialogContent>
    </Dialog>
  );
}
