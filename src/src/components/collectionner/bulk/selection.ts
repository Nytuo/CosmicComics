import * as React from 'react';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';

export type Item = DisplayBook | DisplaySeries;

/** Books of a Jellyfin server and of downloaders are not ours to change. */
export const selectable = (item: Item) => /^(book|series):/.test(item.id);

export interface Selection {
  chosen: ReadonlyMap<string, Item>;
  /** With `range`, everything since the last item chosen. */
  toggle: (item: Item, among: Item[], range?: boolean) => void;
  addAll: (items: Item[]) => void;
  clear: () => void;
}

/** Items picked on a grid, or `null` when it is not the moment to pick. */
export function useSelection(active: boolean): Selection | null {
  const [chosen, setChosen] = React.useState<ReadonlyMap<string, Item>>(
    new Map()
  );
  const last = React.useRef<string | null>(null);

  return React.useMemo(() => {
    if (!active) return null;
    const add = (items: Item[]) =>
      setChosen(
        (now) =>
          new Map([
            ...now,
            ...items.filter(selectable).map((i) => [i.id, i] as const),
          ])
      );
    return {
      chosen,
      toggle: (item, among, range = false) => {
        if (!selectable(item)) return;
        const from = among.findIndex((i) => i.id === last.current);
        const to = among.findIndex((i) => i.id === item.id);
        last.current = item.id;
        if (range && from >= 0 && to >= 0) {
          add(among.slice(Math.min(from, to), Math.max(from, to) + 1));
          return;
        }
        setChosen((now) => {
          const next = new Map(now);
          if (!next.delete(item.id)) next.set(item.id, item);
          return next;
        });
      },
      addAll: add,
      clear: () => setChosen(new Map()),
    };
  }, [active, chosen]);
}
