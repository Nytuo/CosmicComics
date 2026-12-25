import * as ListsAPI from '@/API/ListsAPI';
import * as TauriAPI from '@/API/TauriAPI';
import { isBookItem } from '@/components/collectionner/home/libraryIndex.ts';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { serverOf } from '@/lib/backend';

type Item = DisplayBook | DisplaySeries;

/** The words kept with an item, so that its place outlives its file. */
export async function entryFor(item: Item): Promise<ListsAPI.ListEntry> {
  const series = !isBookItem(item)
    ? item
    : item.series_id
      ? await TauriAPI.getSeriesById(item.series_id).catch(() => null)
      : null;
  return {
    item: item.id,
    series: series?.title ?? item.title,
    number: isBookItem(item) ? (item.issue_number ?? '') : '',
    volume: /\d{4}/.exec(series?.start_date ?? '')?.[0] ?? '',
    year: '',
  };
}

/** Each library has its own list of what to read next, made when needed. */
const wantedIn = (lists: ListsAPI.BookList[], server: string | null) =>
  lists.find((l) => l.want && l.mine && serverOf(l.id) === server);

export async function isWanted(id: string): Promise<boolean> {
  const list = wantedIn(await ListsAPI.getLists(), serverOf(id));
  return !!list?.entries.some((entry) => entry.item === id);
}

/** Adds items of one library to its list, or takes them away. */
export async function setWanted(items: Item[], wanted: boolean) {
  if (items.length === 0) return;
  const server = serverOf(items[0].id);
  const list = wantedIn(await ListsAPI.getLists(), server);
  const ids = new Set(items.map((item) => item.id));
  const known = list?.entries ?? [];
  const entries = wanted
    ? [
        ...known,
        ...(await Promise.all(
          items
            .filter((item) => known.every((e) => e.item !== item.id))
            .map(entryFor)
        )),
      ]
    : known.filter((e) => !e.item || !ids.has(e.item));
  if (!list && entries.length === 0) return;
  await ListsAPI.saveList(
    { name: 'Want to read', ordered: true, want: true, ...list, entries },
    server
  );
}
