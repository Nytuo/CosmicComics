import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronRight, LayoutDashboard } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import MobileCard from '@/components/mobile/MobileCard.tsx';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import HomeEditor from './HomeEditor.tsx';
import { shelfKey, useArrangement, type Shelf } from './homeLayout.ts';
import type { LibraryIndex } from './libraryIndex.ts';
import { shelfItems } from './shelves.ts';

/** Further than anyone scrolls sideways. */
const MAX_ON_SHELF = 40;

type Item = DisplayBook | DisplaySeries;

export function useShelfName() {
  const { t } = useTranslation();
  const { lists } = useArrangement();
  return (shelf: Shelf): string => {
    if (shelf.kind === 'reading') return t('continue_reading');
    if (shelf.kind === 'next') return t('home_next');
    if (shelf.kind === 'want') return t('want_to_read');
    return lists.find((l) => l.id === shelf.id)?.name ?? '';
  };
}

/** The shelves the reader chose for the home page. */
export default function HomeShelves({
  library,
  index,
  onOpen,
  onOpenShelf,
  except,
}: {
  library: {
    books: DisplayBook[];
    series: DisplaySeries[];
    reading: DisplayBook[];
  };
  index: LibraryIndex;
  onOpen: (item: Item) => void;
  /** Opens a list or a filter in full. */
  onOpenShelf: (id: string) => void;
  /** A shelf the page already shows in its own way. */
  except?: Shelf['kind'];
}) {
  const { t } = useTranslation();
  const { layout, lists } = useArrangement();
  const nameOf = useShelfName();
  const [editing, setEditing] = React.useState(false);

  const shelves = React.useMemo(
    () =>
      layout.shelves
        .filter((shelf) => shelf.kind !== except)
        .map((shelf) => ({
          shelf,
          items: shelfItems(shelf, library, index, lists),
        })),
    [layout, library, index, lists, except]
  );

  return (
    <div className="space-y-6">
      {shelves.map(({ shelf, items }) => {
        const name = nameOf(shelf);
        // Its list was deleted since.
        if (!name) return null;
        return (
          <section key={shelfKey(shelf)} aria-label={name}>
            <div className="mb-2 flex items-center gap-2">
              <h2 className="text-lg font-semibold">{name}</h2>
              <span className="text-xs text-muted-foreground tabular-nums">
                {items.length}
              </span>
              {shelf.id && (
                <Button
                  variant="ghost"
                  size="sm"
                  className="ml-auto gap-1 text-muted-foreground"
                  onClick={() => onOpenShelf(shelf.id!)}
                >
                  {t('home_see_all')}
                  <ChevronRight className="size-4" />
                </Button>
              )}
            </div>
            {items.length === 0 ? (
              <p className="text-sm text-muted-foreground">
                {t('nothingHere')}
              </p>
            ) : (
              <ul className="flex gap-3.5 overflow-x-auto pb-3">
                {items.slice(0, MAX_ON_SHELF).map((item) => (
                  <li key={item.id} className="w-32 shrink-0 md:w-40">
                    <MobileCard item={item} onOpen={() => onOpen(item)} />
                  </li>
                ))}
              </ul>
            )}
          </section>
        );
      })}
      <Button
        variant="ghost"
        size="sm"
        className="gap-1.5 text-muted-foreground"
        onClick={() => setEditing(true)}
      >
        <LayoutDashboard className="size-4" />
        {t('home_customize')}
      </Button>
      {editing && <HomeEditor onClose={() => setEditing(false)} />}
    </div>
  );
}
