import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowDown, ArrowUp } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Checkbox } from '@/components/ui/checkbox.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { NativeSelect } from '@/components/ui/native-select.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import {
  refreshArrangement,
  saveLayout,
  shelfKey,
  useArrangement,
  type Shelf,
} from './homeLayout.ts';
import { useShelfName } from './HomeShelves.tsx';

/** Which shelves the home page has, in which order, and what the menu shows. */
export default function HomeEditor({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  const { layout, lists } = useArrangement();
  const nameOf = useShelfName();
  const [shelves, setShelves] = React.useState(layout.shelves);
  const [menu, setMenu] = React.useState(layout.menu);
  const [busy, setBusy] = React.useState(false);

  React.useEffect(() => {
    refreshArrangement();
  }, []);

  const possible: Shelf[] = [
    { kind: 'reading' },
    { kind: 'next' },
    { kind: 'want' },
    ...lists
      .filter((l) => !l.want)
      .map(
        (l): Shelf =>
          l.filter
            ? { kind: 'filter', id: l.id, of: 'series' }
            : { kind: 'list', id: l.id }
      ),
  ];
  const chosen = new Set(shelves.map(shelfKey));
  const rows = [
    ...shelves.filter((s) => nameOf(s)),
    ...possible.filter((s) => !chosen.has(shelfKey(s))),
  ];

  const move = (from: number, to: number) =>
    setShelves((all) => {
      const next = [...all];
      next.splice(to, 0, ...next.splice(from, 1));
      return next;
    });

  const save = async () => {
    setBusy(true);
    try {
      const known = new Set(lists.map((l) => l.id));
      await saveLayout({
        shelves: shelves.filter((s) => !s.id || known.has(s.id)),
        menu: menu.filter((id) => known.has(id)),
      });
      onClose();
    } catch (e) {
      ToasterHandler(String(e), 'error');
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:w-xl sm:max-w-none">
        <DialogHeader>
          <DialogTitle>{t('home_customize')}</DialogTitle>
          <DialogDescription>{t('home_customize_hint')}</DialogDescription>
        </DialogHeader>
        <ul className="divide-y rounded-xl border">
          {rows.map((shelf) => {
            const key = shelfKey(shelf);
            const at = shelves.findIndex((s) => shelfKey(s) === key);
            const on = at >= 0;
            const name = nameOf(shelf);
            return (
              <li
                key={key}
                className="flex flex-wrap items-center gap-x-3 gap-y-2 p-3"
              >
                <label className="flex min-w-40 flex-1 cursor-pointer items-center gap-3">
                  <Checkbox
                    checked={on}
                    onCheckedChange={(v) =>
                      setShelves((all) =>
                        v
                          ? [...all, shelf]
                          : all.filter((s) => shelfKey(s) !== key)
                      )
                    }
                  />
                  <span className="truncate text-sm">{name}</span>
                </label>
                {on && shelf.kind === 'filter' && (
                  <NativeSelect
                    aria-label={`${t('home_filter_shows')}: ${name}`}
                    value={shelf.of ?? 'series'}
                    onChange={(e) =>
                      setShelves((all) =>
                        all.map((s) =>
                          shelfKey(s) === key
                            ? { ...s, of: e.target.value as Shelf['of'] }
                            : s
                        )
                      )
                    }
                  >
                    <option value="series">{t('series')}</option>
                    <option value="books">{t('books')}</option>
                  </NativeSelect>
                )}
                {shelf.id && (
                  <label className="flex cursor-pointer items-center gap-2 text-xs text-muted-foreground">
                    <Checkbox
                      checked={menu.includes(shelf.id)}
                      onCheckedChange={(v) =>
                        setMenu((all) =>
                          v
                            ? [...all, shelf.id!]
                            : all.filter((id) => id !== shelf.id)
                        )
                      }
                    />
                    {t('home_in_menu')}
                  </label>
                )}
                <span className="flex">
                  <Button
                    variant="ghost"
                    size="icon"
                    className="size-8"
                    aria-label={`${t('list_move_up')}: ${name}`}
                    disabled={!on || at === 0}
                    onClick={() => move(at, at - 1)}
                  >
                    <ArrowUp className="size-4" />
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon"
                    className="size-8"
                    aria-label={`${t('list_move_down')}: ${name}`}
                    disabled={!on || at === shelves.length - 1}
                    onClick={() => move(at, at + 1)}
                  >
                    <ArrowDown className="size-4" />
                  </Button>
                </span>
              </li>
            );
          })}
        </ul>
        <div className="flex justify-end gap-2">
          <Button variant="outline" onClick={onClose}>
            {t('cancel')}
          </Button>
          <Button onClick={save} disabled={busy}>
            {t('save')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
