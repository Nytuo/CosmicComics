import * as React from 'react';
import { useTranslation } from 'react-i18next';
import {
  Cloud,
  FolderOpen,
  Network,
  Rss,
  Trash2,
  type LucideIcon,
} from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Card, CardContent } from '@/components/ui/card.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as OpdsAPI from '@/API/OpdsAPI';
import type { OpdsCatalog, PlaceKind } from '@/API/OpdsAPI';
import AddPlace from './AddPlace.tsx';

const ICONS: Record<PlaceKind, LucideIcon> = {
  opds: Rss,
  smb: Network,
  folder: FolderOpen,
  dropbox: Cloud,
  onedrive: Cloud,
};

/** The servers, shares and clouds this app reads from. */
export default function OpdsSection({
  onOpen,
  adding,
  onAddClose,
  onCount,
}: {
  onOpen: (catalog: OpdsCatalog) => void;
  adding: PlaceKind | null;
  onAddClose: () => void;
  onCount: (count: number) => void;
}) {
  const { t } = useTranslation();
  const [catalogs, setCatalogs] = React.useState<OpdsCatalog[]>([]);
  const [removing, setRemoving] = React.useState<string | null>(null);

  const refresh = React.useCallback(() => {
    OpdsAPI.listCatalogs().then(
      (list) => {
        setCatalogs(list);
        onCount(list.length);
      },
      (e) => ToasterHandler(String(e), 'error')
    );
  }, [onCount]);
  React.useEffect(refresh, [refresh]);

  async function remove(id: string) {
    if (removing !== id) {
      setRemoving(id);
      return;
    }
    await OpdsAPI.removeCatalog(id).catch((e) =>
      ToasterHandler(String(e), 'error')
    );
    setRemoving(null);
    refresh();
  }

  return (
    <section className="space-y-4 empty:hidden">
      {catalogs.length > 0 && (
        <h3 className="text-xl font-semibold tracking-tight">
          {t('opds_catalogs')}
        </h3>
      )}
      <div className="grid gap-4 empty:hidden xl:grid-cols-2 2xl:grid-cols-3">
        {catalogs.map((catalog) => {
          const Icon = ICONS[catalog.kind] ?? Rss;
          return (
            <Card key={catalog.id} className="py-3">
              <CardContent className="flex items-center gap-2 px-3">
                <button
                  type="button"
                  className="flex min-w-0 flex-1 items-center gap-3 rounded-md p-2 text-left hover:bg-accent"
                  onClick={() => onOpen(catalog)}
                >
                  <Icon className="h-5 w-5 shrink-0 text-muted-foreground" />
                  <span className="min-w-0">
                    <span className="block truncate font-medium">
                      {catalog.name}
                    </span>
                    <span className="block truncate text-sm text-muted-foreground">
                      {[catalog.username, catalog.url]
                        .filter(Boolean)
                        .join(' · ')}
                    </span>
                  </span>
                </button>
                <Button
                  variant={removing === catalog.id ? 'destructive' : 'ghost'}
                  size="sm"
                  aria-label={`${t('DELETE')} ${catalog.name}`}
                  title={t('opds_remove_hint')}
                  onBlur={() => setRemoving(null)}
                  onClick={() => remove(catalog.id)}
                >
                  <Trash2 className="h-4 w-4" />
                  {removing === catalog.id && t('DELETE')}
                </Button>
              </CardContent>
            </Card>
          );
        })}
      </div>
      {adding && (
        <AddPlace
          kind={adding}
          onClose={onAddClose}
          onAdded={() => {
            onAddClose();
            refresh();
          }}
        />
      )}
    </section>
  );
}
