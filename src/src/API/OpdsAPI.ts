import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/**
 * Books kept elsewhere: other servers' libraries (Komga, Kavita, Calibre…) read
 * over OPDS, shared folders and clouds. All are browsed the same way.
 */

export type CloudKind = 'dropbox' | 'onedrive';
export type PlaceKind = 'opds' | 'smb' | 'folder' | CloudKind;

/** What to do to let the app into a cloud. */
export interface SignIn {
  page: string;
  /** To type on the page. Without one, the page gives a code. */
  code: string | null;
  secret: string;
}

export interface OpdsCatalog {
  id: string;
  name: string;
  url: string;
  username: string;
  kind: PlaceKind;
}

export interface OpdsEntry {
  title: string;
  summary: string;
  authors: string[];
  image: string | null;
  /** Another feed. Missing on books. */
  feed: string | null;
  file: string | null;
  format: string | null;
  /** Where the copy of this device is. */
  path: string | null;
}

export interface OpdsFeed {
  title: string;
  entries: OpdsEntry[];
  next: string | null;
  search: string | null;
}

export const listCatalogs = (): Promise<OpdsCatalog[]> => invoke('opds_list');

export const addCatalog = (
  url: string,
  username: string,
  password: string
): Promise<OpdsCatalog> => invoke('opds_add', { url, username, password });

export const addPlace = (
  kind: 'smb' | 'folder',
  url: string,
  username: string,
  password: string
): Promise<OpdsCatalog> =>
  invoke('remote_add', { kind, url, username, password });

export const beginCloud = (kind: CloudKind, client: string): Promise<SignIn> =>
  invoke('remote_begin', { kind, client });

/** Ends once the reader has let the app in. */
export const connectCloud = (
  kind: CloudKind,
  client: string,
  secret: string,
  code: string
): Promise<OpdsCatalog> =>
  invoke('remote_connect', { kind, client, secret, code });

export const icloudFolder = (): Promise<string | null> =>
  invoke('remote_icloud');

export const removeCatalog = (catalogId: string): Promise<void> =>
  invoke('opds_remove', { catalogId });

export const browse = (
  catalogId: string,
  link: string | null,
  query?: string
): Promise<OpdsFeed> => invoke('opds_browse', { catalogId, link, query });

export async function download(
  catalogId: string,
  entry: OpdsEntry,
  onProgress: (percent: number | null) => void
): Promise<string> {
  const { file, title, format } = entry;
  const stop = await listen<{
    file: string;
    written: number;
    total: number | null;
  }>('opds-download-progress', ({ payload }) => {
    if (payload.file !== file) return;
    onProgress(
      payload.total ? Math.round((payload.written * 100) / payload.total) : null
    );
  });
  try {
    return await invoke('opds_download', { catalogId, file, title, format });
  } finally {
    stop();
  }
}

export const forget = (catalogId: string, file: string): Promise<void> =>
  invoke('opds_forget', { catalogId, file });

export const imageUrl = (catalogId: string, image: string): string =>
  `${convertFileSrc('_', 'opdsimg').slice(0, -1)}${catalogId}/${encodeURIComponent(image)}`;
