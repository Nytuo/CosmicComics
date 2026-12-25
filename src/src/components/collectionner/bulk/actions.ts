import * as TauriAPI from '@/API/TauriAPI';
import * as ListsAPI from '@/API/ListsAPI';
import { serverOf } from '@/lib/backend';
import { entryFor, setWanted } from '@/lib/wantToRead.ts';
import { providerEnum } from '@/utils/utils.ts';
import { isBookItem } from '../home/libraryIndex.ts';
import type { Item } from './selection.ts';

/** Enough to be quick without drowning a small server. */
const AT_ONCE = 4;

export interface Outcome {
  done: number;
  failed: { item: Item; reason: string }[];
}

/** Runs an action on each item. One that fails does not stop the others. */
export async function onEach(
  items: Item[],
  action: (item: Item) => Promise<unknown>,
  onProgress: (done: number) => void
): Promise<Outcome> {
  const waiting = [...items];
  const outcome: Outcome = { done: 0, failed: [] };
  const work = async () => {
    for (let item = waiting.shift(); item; item = waiting.shift()) {
      try {
        await action(item);
        outcome.done++;
      } catch (e) {
        outcome.failed.push({ item, reason: String(e) });
      }
      onProgress(outcome.done + outcome.failed.length);
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, work));
  return outcome;
}

const kindOf = (item: Item) => (isBookItem(item) ? 'book' : 'series');

export async function setStatus(item: Item, status: 'read' | 'unread') {
  const books = isBookItem(item)
    ? [item]
    : await TauriAPI.getBooksBySeries(item.id);
  // One after the other: a long series must not count as one small request.
  for (const book of books) {
    if (book[status]) continue;
    await TauriAPI.updateBookStatusOne(status, book.id);
  }
}

export const setFavorite = (item: Item, favorite: boolean) =>
  TauriAPI.updateFields(kindOf(item), item.id, { favorite });

export const setLock = (item: Item, lock: boolean) =>
  TauriAPI.updateFields(kindOf(item), item.id, { lock });

export async function refreshMetadata(item: Item) {
  const provider = Number(item.provider_id);
  // Nothing to ask, or the reader wants to keep what is there.
  if (item.lock || !provider || provider === providerEnum.MANUAL) return;
  await TauriAPI.refreshMetadataByProvider(item.id, provider, kindOf(item));
}

export const remove = (item: Item) =>
  isBookItem(item)
    ? TauriAPI.deleteBook(item.id)
    : TauriAPI.deleteSeries(item.id);

export interface SeriesChange {
  addGenres: string[];
  removeGenres: string[];
  status: string;
}

export async function editSeries(item: Item, change: SeriesChange) {
  if (isBookItem(item)) return;
  const fields: Record<string, unknown> = {};
  if (change.addGenres.length > 0 || change.removeGenres.length > 0) {
    const gone = new Set(change.removeGenres.map((g) => g.toLowerCase()));
    const kept = [...(item.genres ?? []), ...change.addGenres].filter(
      (g) => !gone.has(g.toLowerCase())
    );
    const seen = new Set<string>();
    fields.genres = kept.filter((g) => {
      const known = seen.has(g.toLowerCase());
      seen.add(g.toLowerCase());
      return !known;
    });
  }
  if (change.status) fields.status = change.status;
  if (Object.keys(fields).length === 0) return;
  await TauriAPI.updateFields('series', item.id, fields);
}

/** Lists hold the books of one library, so each library is served apart. */
export function byLibrary(items: Item[]): Item[][] {
  const groups = new Map<string | null, Item[]>();
  for (const item of items) {
    const server = serverOf(item.id);
    groups.set(server, [...(groups.get(server) ?? []), item]);
  }
  return [...groups.values()];
}

export async function wantAll(items: Item[]) {
  for (const group of byLibrary(items)) await setWanted(group, true);
}

export async function addToList(list: ListsAPI.BookList, items: Item[]) {
  const known = new Set(list.entries.map((e) => e.item));
  const own = items.filter(
    (i) => serverOf(i.id) === serverOf(list.id) && !known.has(i.id)
  );
  const entries = await Promise.all(own.map(entryFor));
  await ListsAPI.saveList({ ...list, entries: [...list.entries, ...entries] });
  return own.length;
}
