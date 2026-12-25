import * as React from 'react';
import * as ListsAPI from '@/API/ListsAPI';
import * as TauriAPI from '@/API/TauriAPI';

/**
 * The home page and the menu as the reader arranged them. Kept with the other
 * preferences, so that a server gives them back in every browser.
 */

export type ShelfKind = 'reading' | 'next' | 'want' | 'list' | 'filter';

export interface Shelf {
  kind: ShelfKind;
  /** The list or saved filter it shows. */
  id?: string;
  /** What a filter looks for. */
  of?: 'series' | 'books';
}

export interface HomeLayout {
  shelves: Shelf[];
  /** Lists and saved filters shown in the menu. */
  menu: string[];
}

const KEY = 'home_layout';
export const DEFAULT_LAYOUT: HomeLayout = {
  shelves: [{ kind: 'reading' }],
  menu: [],
};

export const shelfKey = (shelf: Shelf) => `${shelf.kind}:${shelf.id ?? ''}`;

interface Arrangement {
  layout: HomeLayout;
  lists: ListsAPI.BookList[];
}

let current: Arrangement = { layout: DEFAULT_LAYOUT, lists: [] };
let loading: Promise<void> | null = null;
const listeners = new Set<() => void>();

function publish(next: Partial<Arrangement>) {
  current = { ...current, ...next };
  listeners.forEach((changed) => changed());
}

function readLayout(value: unknown): HomeLayout {
  const saved = value as Partial<HomeLayout> | null | undefined;
  if (!saved || !Array.isArray(saved.shelves)) return DEFAULT_LAYOUT;
  return {
    shelves: saved.shelves.filter((s) => typeof s?.kind === 'string'),
    menu: Array.isArray(saved.menu)
      ? saved.menu.filter((id) => typeof id === 'string')
      : [],
  };
}

const parsed = (config: unknown): Record<string, unknown> =>
  (typeof config === 'string' ? JSON.parse(config) : config) ?? {};

/** To call when lists or filters changed. */
export async function refreshArrangement() {
  const [config, lists] = await Promise.all([
    TauriAPI.getUserConfig().catch(() => null),
    ListsAPI.getLists().catch(() => current.lists),
  ]);
  publish({
    lists: lists ?? [],
    ...(config && { layout: readLayout(parsed(config)[KEY]) }),
  });
}

export async function saveLayout(layout: HomeLayout) {
  // Read again: the reader's other preferences live in the same place.
  const config = parsed(await TauriAPI.getUserConfig());
  await TauriAPI.writeUserConfig({ ...config, [KEY]: layout });
  publish({ layout });
}

export function useArrangement(): Arrangement {
  React.useEffect(() => {
    loading ??= refreshArrangement();
  }, []);
  return React.useSyncExternalStore(
    (changed) => {
      listeners.add(changed);
      return () => listeners.delete(changed);
    },
    () => current
  );
}
