import { callServer, invoke } from '@/lib/backend';
import { IS_WEB } from '@/lib/platform';

/** Collections, reading lists and saved filters. */

export interface ListEntry {
  /** `book:…` or `series:…`, or nothing while it is not in the library. */
  item: string | null;
  series: string;
  number: string;
  volume: string;
  year: string;
}

export interface BookList {
  id: string;
  name: string;
  description: string;
  /** A reading list has an order, a collection has none. */
  ordered: boolean;
  public: boolean;
  /** Sent to the Kobo of its owner. Servers only. */
  kobo: boolean;
  /** What the user wants to read next: one list per library. */
  want: boolean;
  /** Whether the user may change it. */
  mine: boolean;
  entries: ListEntry[];
  /** Set on saved filters, which have no entries. */
  filter: Record<string, unknown> | null;
  updated_at: string;
}

export type ListDraft = Pick<BookList, 'name'> & Partial<BookList>;

/** The lists of this device and of every server. */
export const getLists = (): Promise<BookList[]> => invoke('get_lists', {});

/** A new list goes to `server`; one that exists stays where it is. */
export const saveList = (
  list: ListDraft,
  server: string | null = null
): Promise<BookList> =>
  server && !list.id
    ? callServer(server, 'save_list', { list })
    : invoke('save_list', { list });

export const deleteList = (listId: string): Promise<void> =>
  invoke('delete_list', { listId });

export const importCbl = (
  content: string,
  server: string | null = null
): Promise<BookList> =>
  server
    ? callServer(server, 'import_cbl', { content })
    : invoke('import_cbl', { content });

/** Resolves to false when the user changed their mind. */
export async function exportCbl(list: BookList): Promise<boolean> {
  const content = await invoke<string>('export_cbl', { listId: list.id });
  if (!IS_WEB) {
    return invoke<boolean>('save_cbl_file', { name: list.name, content });
  }
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([content], { type: 'text/xml' }));
  link.download = `${list.name}.cbl`;
  link.click();
  URL.revokeObjectURL(link.href);
  return true;
}
