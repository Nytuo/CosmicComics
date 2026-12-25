import { invoke } from '@tauri-apps/api/core';

export type TrackerService =
  | 'anilist'
  | 'myanimelist'
  | 'kitsu'
  | 'mangaupdates'
  | 'shikimori'
  | 'mangabaka';

/** A reader's account on a service. */
export interface TrackerAccount {
  service: TrackerService;
  name: string;
  /** Why nothing is sent any more. */
  error: string | null;
}

/** A series as a service knows it. */
export interface TrackerMatch {
  id: string;
  title: string;
}

/** What a series of the library is on a service. */
export interface TrackerLink {
  service: TrackerService;
  /** Empty when it is not tracked there. */
  media: string;
  title: string;
  page: string | null;
  /** Nothing chosen yet: looked for when a book is finished. */
  automatic: boolean;
}

type Call = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

/** The accounts of this device, or of the server `call` talks to. */
export const trackerApi = (call: Call = invoke) => ({
  status: () => call<TrackerAccount[]>('tracker_status'),
  begin: (service: TrackerService, client: string) =>
    call<string>('tracker_begin', { service, client }),
  connect: (service: TrackerService, name: string, secret: string) =>
    call<TrackerAccount>('tracker_connect', { service, name, secret }),
  disconnect: (service: TrackerService) =>
    call<void>('tracker_disconnect', { service }),
  sendEverything: () => call<number>('tracker_send_everything'),
  links: (seriesId: string) =>
    call<TrackerLink[]>('tracker_links', { seriesId }),
  search: (service: TrackerService, query: string) =>
    call<TrackerMatch[]>('tracker_search', { service, query }),
  link: (
    seriesId: string,
    service: TrackerService,
    found: TrackerMatch | null
  ) => call<void>('tracker_link', { seriesId, service, found }),
});

export type TrackerApi = ReturnType<typeof trackerApi>;

export interface ServiceInfo {
  id: TrackerService;
  name: string;
  /**
   * How one connects: with a `client` registered there and the token or code
   * its page gives, with a `token` made on the site, or with the `password` of
   * the account.
   */
  signIn: 'client' | 'token' | 'password';
  /** Where to make a client or a token. */
  settings: string;
  /** Where the service has to send users back. */
  back?: string;
  /** Identifies the app. Public, and set when the app is built. */
  builtIn?: string;
}

export const SERVICES: ServiceInfo[] = [
  {
    id: 'anilist',
    name: 'AniList',
    signIn: 'client',
    settings: 'https://anilist.co/settings/developer',
    back: 'https://anilist.co/api/v2/oauth/pin',
    builtIn: import.meta.env.VITE_ANILIST_CLIENT_ID,
  },
  {
    id: 'myanimelist',
    name: 'MyAnimeList',
    signIn: 'client',
    settings: 'https://myanimelist.net/apiconfig',
    back: 'http://localhost',
    builtIn: import.meta.env.VITE_MAL_CLIENT_ID,
  },
  {
    id: 'kitsu',
    name: 'Kitsu',
    signIn: 'password',
    settings: 'https://kitsu.app',
  },
  {
    id: 'mangaupdates',
    name: 'MangaUpdates',
    signIn: 'password',
    settings: 'https://www.mangaupdates.com',
  },
  {
    id: 'shikimori',
    name: 'Shikimori',
    signIn: 'client',
    settings: 'https://shikimori.io/oauth/applications',
    back: 'urn:ietf:wg:oauth:2.0:oob',
    builtIn: import.meta.env.VITE_SHIKIMORI_CLIENT_ID,
  },
  {
    id: 'mangabaka',
    name: 'MangaBaka',
    signIn: 'token',
    settings: 'https://mangabaka.org',
  },
];

export const serviceName = (id: TrackerService) =>
  SERVICES.find((s) => s.id === id)?.name ?? id;
