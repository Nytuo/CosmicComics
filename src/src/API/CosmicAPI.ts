import { careApi } from '@/API/CareAPI';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { openUrl } from '@tauri-apps/plugin-opener';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook';
import { IS_WEB } from '@/lib/platform';
import { callServer, forgetCosmicServers } from '@/lib/backend';
import { trackerApi } from './TrackerAPI';
import type { CredentialDefinition } from '@/API/TauriAPI';

/** Cosmic Comics servers: signing in to them, and administering them. */

export interface ServerUser {
  id: string;
  name: string;
  role: 'admin' | 'user';
  can_edit: boolean;
  /** `null` gives access to every library. */
  libraries: string[] | null;
  created_at: string;
}

export interface CosmicServerInfo {
  id: string;
  name: string;
  url: string;
  version: string;
  user: ServerUser;
  allow_insecure: boolean;
}

export interface FoundServer {
  url: string;
  id: string;
  name: string;
  version: string;
  setup_required: boolean;
  /** Name of the service readers can also sign in with. */
  oidc: string | null;
}

export const isUnauthorized = (e: unknown) => String(e) === 'unauthorized';

export const findServer = (
  url: string,
  allowInsecure: boolean
): Promise<FoundServer> => invoke('cosmic_find_server', { url, allowInsecure });

export async function login(request: {
  url: string;
  username: string;
  password: string;
  setupCode?: string;
  allowInsecure: boolean;
}): Promise<CosmicServerInfo> {
  const server = await invoke<CosmicServerInfo>('cosmic_login', request);
  forgetCosmicServers();
  return server;
}

const OIDC_POLL_MS = 2000;

/**
 * Signs in with the provider of a server: `onStart` gets the code to show while
 * the browser is open. `null` once `signal` says to stop.
 */
export async function loginWithProvider(
  url: string,
  allowInsecure: boolean,
  onStart: (code: string) => void,
  signal: AbortSignal
): Promise<CosmicServerInfo | null> {
  const start = await invoke<{ url: string; code: string; poll: string }>(
    'cosmic_oidc_begin',
    { url, allowInsecure }
  );
  onStart(start.code);
  await openUrl(start.url);
  while (!signal.aborted) {
    await new Promise((resolve) => window.setTimeout(resolve, OIDC_POLL_MS));
    if (signal.aborted) break;
    const server = await invoke<CosmicServerInfo | null>('cosmic_oidc_poll', {
      url,
      poll: start.poll,
      allowInsecure,
    });
    if (server) {
      forgetCosmicServers();
      return server;
    }
  }
  return null;
}

export async function refreshServer(
  serverId: string
): Promise<CosmicServerInfo> {
  const server = await invoke<CosmicServerInfo>('cosmic_refresh_server', {
    serverId,
  });
  forgetCosmicServers();
  return server;
}

export async function removeServer(serverId: string): Promise<void> {
  await invoke('cosmic_remove_server', { serverId });
  forgetCosmicServers();
}

/** A server's book kept on the device. */
export interface KeptBook {
  book: DisplayBook;
  series: DisplaySeries | null;
  size: number;
  downloaded_at: string;
}

export interface OfflineProgress {
  key: string;
  title: string;
  index: number;
  count: number;
  /** Pages of the current book. */
  done: number;
  total: number;
}

export const listOffline = (): Promise<KeptBook[]> =>
  IS_WEB ? Promise.resolve([]) : invoke('cosmic_offline_list');

export async function downloadOffline(
  serverId: string,
  bookIds: string[],
  key: string,
  onProgress: (progress: OfflineProgress) => void
): Promise<void> {
  const stop = await listen<OfflineProgress>(
    'cosmic-offline-progress',
    ({ payload }) => payload.key === key && onProgress(payload)
  );
  try {
    await invoke('cosmic_offline_download', { serverId, bookIds, key });
  } finally {
    stop();
  }
}

export const removeOffline = (
  serverId: string,
  bookIds: string[]
): Promise<void> => invoke('cosmic_offline_remove', { serverId, bookIds });

export interface ServerLibrary {
  id: string;
  name: string;
  /** Virtual path, the one its series are under. */
  path: string;
  /** Real folder, for administrators only. */
  folder?: string;
  local_only: boolean;
}

export interface ScanStatus {
  running: boolean;
  current: string;
  done: number;
  total: number;
  added_series: number;
  added_books: number;
  missing_books: number;
  finished_at: string | null;
  errors: string[];
}

export interface ScanSettings {
  /** 0 turns the regular scans off. */
  interval_minutes: number;
  /** Scan as soon as a folder changes. */
  watch: boolean;
}

export interface AnalysisSettings {
  /** Find the panels of every page in advance. */
  panels: boolean;
  /** Read the words of every page in advance. */
  text: boolean;
  engine: 'simple' | 'ai';
  /** Language of the books, under the name of its Tesseract data. */
  language: string;
  /** Libraries in another language, by id. Empty: their words are not read. */
  libraries: Record<string, string>;
}

export interface AnalysisStatus {
  running: boolean;
  current: string;
  page: number;
  pages: number;
  done: number;
  total: number;
  finished_at: string | null;
  errors: string[];
  /** Empty when the server has no Tesseract. */
  languages: string[];
  model: {
    installed: boolean;
    downloading: boolean;
    percent: number;
    error: string | null;
  };
}

export interface FolderListing {
  path: string;
  parent: string | null;
  folders: { name: string; path: string }[];
}

/** A password for one app or e-reader. */
export interface AppKey {
  id: string;
  name: string;
  created_at: string;
  used_at: string | null;
}

export interface UserForm {
  name: string;
  password?: string;
  role: ServerUser['role'];
  can_edit: boolean;
  libraries: string[] | null;
}

/**
 * Commands of one server. `null` is the server the browser client was loaded
 * from.
 */
export function serverApi(serverId: string | null) {
  const call = <T>(command: string, args: Record<string, unknown> = {}) =>
    serverId
      ? callServer<T>(serverId, command, args)
      : invoke<T>(command, args);
  return {
    libraries: () => call<ServerLibrary[]>('get_all_scan_paths'),
    createLibrary: (name: string, path: string, localOnly: boolean) =>
      call<void>('create_scan_path', { name, path, localOnly }),
    updateLibrary: (
      scanPathId: string,
      name: string,
      path: string,
      localOnly: boolean
    ) => call<void>('update_scan_path', { scanPathId, name, path, localOnly }),
    deleteLibrary: (scanPathId: string) =>
      call<void>('delete_scan_path', { scanPathId }),
    scan: () => call<ScanStatus>('scan_all_libraries'),
    scanStatus: () => call<ScanStatus>('server_scan_status'),
    scanSettings: () => call<ScanSettings>('server_get_scan_settings'),
    saveScanSettings: (settings: ScanSettings) =>
      call<void>('server_save_scan_settings', { settings }),
    analysisSettings: () =>
      call<AnalysisSettings>('server_get_analysis_settings'),
    saveAnalysisSettings: (settings: AnalysisSettings) =>
      call<void>('server_save_analysis_settings', { settings }),
    analysisStatus: () => call<AnalysisStatus>('server_analysis_status'),
    downloadPanelModel: () => call<void>('server_download_panel_model'),
    browse: (path: string | null) =>
      call<FolderListing>('server_browse_folders', { path }),
    users: () => call<ServerUser[]>('server_list_users'),
    createUser: (user: UserForm) =>
      call<ServerUser>('server_create_user', { user }),
    updateUser: (userId: string, user: UserForm) =>
      call<ServerUser>('server_update_user', { userId, user }),
    deleteUser: (userId: string) =>
      call<void>('server_delete_user', { userId }),
    changePassword: (current: string, next: string) =>
      call<void>('server_change_password', { current, new: next }),
    appKeys: () => call<AppKey[]>('server_list_keys'),
    createAppKey: (name: string) =>
      call<{ key: AppKey; secret: string }>('server_create_key', { name }),
    deleteAppKey: (keyId: string) => call<void>('server_delete_key', { keyId }),
    tracker: trackerApi(call),
    care: careApi(call),
    provider: () =>
      call<{ name: string; linked: boolean } | null>('server_get_oidc'),
    /** Address where the user links their account to the provider. */
    linkProvider: () => call<string>('server_link_oidc'),
    credentialDefinitions: () =>
      call<CredentialDefinition[]>('get_credential_definitions'),
    credentials: () => call<Record<string, string>>('get_api_credentials'),
    saveCredentials: (credentials: Record<string, string>) =>
      call<void>('save_api_credentials', { credentials }),
  };
}

export type ServerApi = ReturnType<typeof serverApi>;
