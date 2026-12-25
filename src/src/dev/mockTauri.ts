/**
 * Dev-only harness: lets the UI run in a plain browser (no Rust backend) with
 * fake data, so layouts can be checked at any viewport size.
 *
 *   npm run dev:vite  →  http://localhost:1420/?mock=mobile   (or ?mock=desktop)
 *
 * The flavour is kept in sessionStorage by main.tsx (`?mock=off` clears it).
 * Only imported behind `import.meta.env.DEV`, so it never ships.
 */
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';

const mockPlugin = {
  id: 'mangadex',
  name: 'MangaDex',
  version: '1.0.0',
  description: 'Manga translated by fans, in many languages.',
  author: 'Cosmic Comics',
  homepage: 'https://mangadex.org',
  hosts: ['api.mangadex.org', '*.mangadex.network'],
  settings: [
    { key: 'languages', label: 'Languages', secret: false, default: 'en' },
  ],
  url: null,
  enabled: true,
  values: { languages: 'en' },
};
const annotations: { book_id: string }[] = [];

const opdsCatalog = {
  id: 'komga',
  name: 'Komga',
  url: 'https://komga.example.org/opds/v1.2/catalog',
  username: 'reader',
  kind: 'opds',
};

type Flavor = 'mobile' | 'desktop';

const SERIES = [
  { title: 'Nebula Riders', hue: 265, volumes: 6, read: 3 },
  { title: 'Iron Sparrow', hue: 12, volumes: 4, read: 4 },
  { title: 'Paper Moons', hue: 195, volumes: 5, read: 0 },
  { title: 'Kaiju Cafe', hue: 140, volumes: 3, read: 1 },
  { title: 'The Long Orbit', hue: 45, volumes: 8, read: 2 },
];
const PAGES_PER_BOOK = 24;

const hash = (s: string) =>
  [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) | 0, 7) >>> 0;

const svgUri = (svg: string) =>
  `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg).replace(
    /[()']/g,
    (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`
  )}`;

function coverUri(title: string, hue: number, volume?: number) {
  return svgUri(`<svg xmlns="http://www.w3.org/2000/svg" width="400" height="600" viewBox="0 0 400 600">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="hsl(${hue},70%,45%)"/><stop offset="1" stop-color="hsl(${(hue + 50) % 360},70%,18%)"/>
  </linearGradient></defs>
  <rect width="400" height="600" fill="url(#g)"/>
  <circle cx="300" cy="150" r="90" fill="hsl(${hue},90%,70%)" opacity=".35"/>
  <circle cx="90" cy="420" r="140" fill="hsl(${hue},80%,60%)" opacity=".2"/>
  <text x="30" y="470" font-family="Impact, sans-serif" font-size="46" fill="#fff">${title}</text>
  ${volume ? `<text x="30" y="530" font-family="sans-serif" font-size="30" fill="#fff" opacity=".8">Vol. ${volume}</text>` : ''}
</svg>`);
}

function pageUri(bookPath: string, page: number) {
  const hue = hash(bookPath) % 360;
  const wide = page % 11 === 10;
  const w = wide ? 1800 : 1200;
  const h = 1800;
  const panels = wide
    ? [[40, 40, 1720, 1720]]
    : page % 3 === 0
      ? [
          [40, 40, 1120, 700],
          [40, 780, 540, 980],
          [620, 780, 540, 980],
        ]
      : [
          [40, 40, 540, 840],
          [620, 40, 540, 840],
          [40, 920, 1120, 840],
        ];
  const rects = panels
    .map(
      (
        [x, y, pw, ph],
        i
      ) => `<rect x="${x}" y="${y}" width="${pw}" height="${ph}" fill="hsl(${(hue + i * 35) % 360},55%,${72 - i * 8}%)" stroke="#111" stroke-width="10"/>
      <circle cx="${x + pw * 0.65}" cy="${y + ph * 0.4}" r="${Math.min(pw, ph) * 0.22}" fill="hsl(${(hue + i * 35 + 180) % 360},60%,35%)"/>
      <text x="${x + 24}" y="${y + 70}" font-family="Impact, sans-serif" font-size="56" fill="#111">${i + 1}</text>`
    )
    .join('');
  return svgUri(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">
  <rect width="${w}" height="${h}" fill="#fbfaf5"/>${rects}
  <text x="${w / 2}" y="${h - 4}" text-anchor="middle" font-family="sans-serif" font-size="30" fill="#555">${page}</text>
</svg>`);
}

const pageName = (i: number) => `page_${String(i + 1).padStart(3, '0')}.svg`;

interface MockBook {
  id: string;
  series_id: string;
  path: string;
  title: string;
  volume: number;
  hue: number;
  lastPage: number;
  status: 'read' | 'reading' | 'unread';
}

const seriesRows = SERIES.map((s, i) => ({ ...s, id: `series:${i}` }));
const books: MockBook[] = seriesRows.flatMap((s) =>
  Array.from({ length: s.volumes }, (_, v) => {
    const status =
      v < s.read ? 'read' : v === s.read && s.read > 0 ? 'reading' : 'unread';
    return {
      id: `book:${s.id.replace(':', '-')}-vol-${v + 1}`,
      series_id: s.id,
      path: `/mock/library/${s.title}/Vol ${v + 1}`,
      title: `${s.title} #${v + 1}`,
      volume: v + 1,
      hue: s.hue,
      status: status as MockBook['status'],
      lastPage:
        status === 'read' ? PAGES_PER_BOOK - 1 : status === 'reading' ? 9 : 0,
    };
  })
);

const toBook = (b: MockBook) => ({
  id: b.id,
  external_id: '',
  provider_id: 0,
  provider_name: 'manual',
  title: b.title,
  path: b.path,
  cover_url: coverUri(
    seriesRows.find((s) => s.id === b.series_id)!.title,
    b.hue,
    b.volume
  ),
  description:
    'A mock issue used to check the layout without the Rust backend.',
  issue_number: String(b.volume),
  format: 'cbz',
  page_count: PAGES_PER_BOOK,
  creators: [{ name: 'Mock Author', role: 'writer' }],
  characters: [],
  read: b.status === 'read',
  reading: b.status === 'reading',
  unread: b.status === 'unread',
  favorite: b.volume === 1 && b.hue === 265,
  note: null,
  lock: false,
  reading_progress: {
    last_page: b.lastPage,
    page_count: PAGES_PER_BOOK,
    percentage: Math.round((b.lastPage / (PAGES_PER_BOOK - 1)) * 100),
  },
  extra: {},
  series_id: b.series_id,
});

const toSeries = (s: (typeof seriesRows)[number]) => ({
  id: s.id,
  external_id: '',
  provider_id: 0,
  provider_name: 'manual',
  title: s.title,
  path: `/mock/library/${s.title}`,
  cover_url: coverUri(s.title, s.hue),
  bg_url: coverUri(s.title, s.hue),
  description: 'A mock series.',
  status: 'Ongoing',
  start_date: '2021-01-01',
  end_date: '',
  score: 8,
  genres: ['Sci-Fi', 'Adventure'],
  volumes: s.volumes,
  chapters: null,
  characters: [],
  staff: [],
  note: null,
  favorite: false,
  lock: false,
  book_count: s.volumes,
  read_count: s.read,
  read_progress_text: `${s.read}/${s.volumes}`,
  extra: { links: changes[s.id]?.['extra.links'] ?? [] },
});

const stats = () => ({
  generated_at: new Date().toISOString(),
  totals: {
    books: books.length,
    series: seriesRows.length,
    read: 8,
    reading: 2,
    unread: 16,
    favorites: 1,
    rated: 0,
    average_rating: 0,
    pages: 640,
    size_bytes: 1.2e9,
  },
  reading: {
    total_secs: 86400,
    sessions: 42,
    average_session_secs: 1800,
    longest_session_secs: 7200,
    pages_read: 900,
    pages_per_hour: 38,
    active_days: 19,
    current_streak: 4,
    longest_streak: 9,
    books_finished: 8,
  },
  daily: Array.from({ length: 30 }, (_, i) => ({
    date: new Date(Date.now() - (29 - i) * 864e5).toISOString().slice(0, 10),
    secs: (hash(String(i)) % 3000) + 300,
    pages: hash(String(i)) % 90,
    books: hash(String(i)) % 3,
  })),
  by_weekday: [3, 5, 2, 6, 4, 9, 8],
  by_hour: Array.from({ length: 24 }, (_, i) => (i > 17 ? i - 15 : 1)),
  finished_by_month: [],
  added_by_month: [],
  formats: [
    { key: 'cbz', count: 20 },
    { key: 'pdf', count: 6 },
  ],
  sources: [{ key: 'local', count: 26 }],
  ratings: [0, 0, 1, 2, 3, 4, 3, 2, 1, 0],
  genres: [
    { key: 'Sci-Fi', count: 18 },
    { key: 'Adventure', count: 9 },
  ],
  creators: [{ key: 'Mock Author', count: 26 }],
  time_by_format: [{ key: 'cbz', secs: 70000 }],
  top_series: seriesRows.map((s, i) => ({
    key: s.title,
    secs: 20000 - i * 3000,
  })),
  top_books: books
    .slice(0, 5)
    .map((b, i) => ({ key: b.title, secs: 9000 - i * 1200 })),
  recent: books.slice(0, 4).map((b) => ({
    title: b.title,
    source: 'local',
    started_at: new Date().toISOString(),
    duration_secs: 1500,
    pages_read: 20,
    completed: false,
  })),
  warnings: [],
});

const entry = (volume: number) => ({
  item:
    books.find((b) => b.series_id === seriesRows[0].id && b.volume === volume)
      ?.id ?? null,
  series: SERIES[0].title,
  number: String(volume),
  volume: '2021',
  year: '',
});
const lists: Record<string, any>[] = [
  {
    id: 'list:1',
    name: 'Nebula event',
    description: 'A mock reading list with a book that is not there.',
    ordered: true,
    public: false,
    mine: true,
    entries: [1, 2, 4, 9].map(entry),
    filter: null,
    updated_at: '',
  },
];

const trackerAccounts = [
  { service: 'anilist', name: 'Mock', error: null as string | null },
];
let searched = false;
const backups = [
  {
    name: 'before-restore-1.cosmicbackup',
    made_at: '2026-01-05T10:00:00Z',
    version: '3.0.0',
    size: 81234,
    counts: { book: 26, series: 5 } as Record<string, number>,
    folders: ['/mock/library'],
  },
];
const userConfig: Record<string, unknown> = {
  Page_Counter: true,
  Background_color: 'rgb(0,0,0)',
};
const changes: Record<string, Record<string, unknown>> = {};
const reviews: Record<string, any> = {};
const bookmarks: { id: string; book_id: string; page: number }[] = [];

export function installTauriMock() {
  const flavor = (sessionStorage.getItem('mockTauri') ?? 'desktop') as Flavor;
  const mobile = flavor === 'mobile';
  let streaming = false;

  mockWindows('main');
  mockIPC(
    (cmd, args) => {
      const a = (args ?? {}) as Record<string, any>;
      switch (cmd) {
        case 'get_analytics_consent': {
          const v = sessionStorage.getItem('mockAnalytics');
          return v === null ? null : JSON.parse(v);
        }
        case 'set_analytics_consent':
          sessionStorage.setItem(
            'mockAnalytics',
            JSON.stringify({ usage: a.usage, errors: a.errors })
          );
          return null;
        case 'plugin:aptabase|track_error':
        case 'plugin:aptabase|track_event':
          console.log('[mock] track_event', JSON.stringify(a));
          return null;
        case 'get_platform_capabilities':
          return {
            platform: mobile ? 'ios' : 'macos',
            mobile,
            ai: !mobile,
            downloaders: !mobile,
            pdf: !mobile,
            documents: true,
            updater: !mobile,
            local_import: mobile,
            extensions: ['cbz', 'cbr', 'pdf', 'epub'],
          };
        case 'get_base_path':
          return '/mock';
        case 'get_app_version':
          return '3.0.0-mock';
        case 'get_user_config':
          return userConfig;
        case 'write_user_config':
          Object.assign(userConfig, a.config);
          return null;
        case 'update_fields': {
          const { id, fields } = a.payload;
          changes[id] = { ...changes[id], ...fields };
          return null;
        }
        case 'get_all_books':
          return books.map(toBook);
        case 'get_all_series':
          return seriesRows.map(toSeries);
        case 'get_book_by_id':
          return toBook(books.find((b) => b.id === a.bookId) ?? books[0]);
        case 'get_books_by_path':
          return books.filter((b) => b.path === a.path).map(toBook);
        case 'get_books_by_series':
          return books.filter((b) => b.series_id === a.seriesId).map(toBook);
        case 'get_series_by_id':
          return toSeries(
            seriesRows.find((s) => s.id === a.seriesId) ?? seriesRows[0]
          );
        case 'cosmic_list_servers':
        case 'cosmic_offline_list':
          return [];
        case 'opds_list':
          return [
            opdsCatalog,
            { ...opdsCatalog, id: 'nas', name: 'Comics (nas)', kind: 'smb' },
          ];
        case 'opds_add':
        case 'remote_add':
        case 'remote_connect':
          return opdsCatalog;
        case 'remote_begin':
          return { page: '', code: null, secret: 's' };
        case 'remote_icloud':
          return '/mock/iCloud';
        case 'opds_browse':
          return {
            title: a.link ? 'Series' : 'Komga',
            next: null,
            search: 'https://komga.example.org/search?q={searchTerms}',
            entries: a.link
              ? [1, 2, 3].map((n) => ({
                  title: `Saga ${n}`,
                  summary: 'Two soldiers from opposite sides of a war.',
                  authors: ['Brian K. Vaughan'],
                  image: null,
                  feed: null,
                  file: `https://komga.example.org/${n}.cbz`,
                  format: 'cbz',
                  path: n === 1 ? '/opds/saga.cbz' : null,
                }))
              : ['Recently added', 'All series'].map((title) => ({
                  title,
                  summary: '',
                  authors: [],
                  image: null,
                  feed: `https://komga.example.org/${title}`,
                  file: null,
                  format: null,
                  path: null,
                })),
          };
        case 'tracker_status':
          return trackerAccounts;
        case 'tracker_connect':
          trackerAccounts.push({
            service: a.service,
            name: 'Mock',
            error: null,
          });
          return trackerAccounts[trackerAccounts.length - 1];
        case 'tracker_links':
          return trackerAccounts.map(({ service }) => ({
            service,
            media: '',
            title: '',
            page: null,
            automatic: true,
          }));
        case 'tracker_search':
          return [{ id: '1', title: a.query }];
        case 'list_backups':
          return backups;
        case 'create_backup':
        case 'import_backup':
          backups.unshift({
            ...backups[0],
            name: `cosmic-${backups.length}.cosmicbackup`,
            made_at: new Date().toISOString(),
          });
          return backups[0];
        case 'delete_backup':
          backups.splice(
            backups.findIndex((b) => b.name === a.name),
            1
          );
          return null;
        case 'find_duplicates':
          searched = true;
          return null;
        case 'get_duplicates':
          return {
            running: false,
            done: 26,
            total: 26,
            searched_at: searched ? new Date().toISOString() : null,
            groups: searched
              ? [true, false].map((identical, i) => ({
                  identical,
                  books: [0, 1].map((n) => ({
                    id: books[i * 8 + n].id,
                    file: `/mock/library/${books[i * 8 + n].title}.cbz`,
                    size: 5e7 + (identical ? 0 : n * 1e7),
                  })),
                }))
              : [],
            pages: searched
              ? [1, 2, 3].map((n) => ({
                  key: `page-${n}`,
                  preview: coverUri('Advert', n * 90),
                  places: books
                    .slice(0, 3 + n)
                    .map((b) => ({ id: b.id, page: 9 })),
                }))
              : [],
          };
        case 'remove_duplicates':
          return { changed: a.remove.length, errors: [] };
        case 'remove_repeated_pages':
          return { changed: 4, errors: [] };
        case 'get_reviews':
          return a.item
            ? [reviews[a.item]].filter(Boolean)
            : Object.values(reviews);
        case 'save_review':
          return (reviews[a.review.item] = {
            ...a.review,
            updated_at: new Date().toISOString(),
          });
        case 'get_lists':
          return lists;
        case 'save_list': {
          const saved = {
            id: `list:${lists.length + 1}`,
            description: '',
            ordered: false,
            public: false,
            mine: true,
            entries: [],
            filter: null,
            updated_at: '',
            ...a.list,
          };
          const at = lists.findIndex((l) => l.id === saved.id);
          if (at >= 0) lists[at] = saved;
          else lists.push(saved);
          return saved;
        }
        case 'delete_list':
          lists.splice(
            lists.findIndex((l) => l.id === a.listId),
            1
          );
          return null;
        case 'tracker_send_everything':
          return 3;
        case 'get_annotations':
          return annotations.filter((n) => n.book_id === a.bookId);
        case 'save_annotation':
          return a.annotation;
        case 'delete_annotation':
          return null;
        case 'get_bookmarks':
          return bookmarks.filter((b) => !a.bookId || b.book_id === a.bookId);
        case 'create_bookmark':
          bookmarks.push({
            id: `bm-${bookmarks.length}`,
            book_id: a.bookId,
            page: a.page,
          });
          return null;
        case 'delete_bookmark': {
          const at = bookmarks.findIndex((b) => b.id === a.bookmarkId);
          if (at >= 0) bookmarks.splice(at, 1);
          return null;
        }
        case 'toggle_favorite':
          return true;
        case 'is_directory':
        case 'check_pdfium':
        case 'check_ai_model':
        case 'check_upscaler_model':
          return true;
        case 'get_ai_models_status':
          return {
            hardware: 'Apple Metal (GPU Accelerated)',
            panel_model: {
              installed: true,
              path: '/mock/model.onnx',
              size_bytes: 42000000,
            },
            upscaler_model: {
              installed: true,
              path: '/mock/upscaler.onnx',
              size_bytes: 65000000,
            },
            upscale_cache_bytes: 12500000,
          };
        case 'delete_ai_model':
        case 'delete_upscaler_model':
          return null;
        case 'download_upscaler_model':
        case 'clear_upscale_cache':
          return null;
        case 'upscale_page':
          return 'cached_upscaled.jpg';
        case 'streaming_server_status':
          return {
            running: streaming,
            port: streaming ? 8089 : 0,
            lan_addresses: streaming ? ['http://192.168.1.10:8089'] : [],
            client_count: 0,
          };
        case 'streaming_server_start':
          streaming = true;
          return {
            running: true,
            port: 8089,
            lan_addresses: ['http://192.168.1.10:8089'],
            client_count: 0,
          };
        case 'streaming_server_stop':
          streaming = false;
          return null;
        case 'streaming_server_get_ips':
          return ['http://192.168.1.10:8089'];
        case 'streaming_remote_books':
          return [1, 2, 3].map((n) => ({
            id: `desktop-${n}`,
            title: `Nebula Riders #${n}`,
            page_count: PAGES_PER_BOOK,
            series_id: 'desktop-series',
            series_title: 'Nebula Riders',
            last_page: 0,
          }));
        case 'streaming_remote_page':
          return pageUri(String(a.bookId), Number(a.page));
        case 'streaming_remote_progress':
        case 'plugin_list':
          return [mockPlugin];
        case 'plugin_catalog':
          return {
            plugins: [
              {
                id: 'mangadex',
                name: 'MangaDex',
                description: '',
                version: '1.1.0',
                url: 'https://example.com/mangadex.js',
                catalog: 'Cosmic Comics',
              },
              {
                id: 'webcomic',
                name: 'Some webcomic',
                description: 'One page a day',
                version: '1.0.0',
                url: 'https://example.com/webcomic.js',
                catalog: 'Friends of comics',
              },
            ],
            catalogs: ['https://example.com/index.json'],
            failed: [],
          };
        case 'plugin_inspect':
          return {
            key: 'x',
            manifest: { ...mockPlugin, version: '1.1.0' },
            installed: '1.0.0',
            new_hosts: ['*.mangadex.network'],
          };
        case 'plugin_browse':
          return seriesRows.map((s) => ({
            id: s.id,
            title: s.title,
            subtitle: '2024 · ongoing',
            cover: null,
          }));
        case 'plugin_details':
          return {
            id: a.item,
            title: 'Kaiju Cafe',
            description: 'Coffee, and monsters.',
            writers: ['A. Writer'],
            artists: ['An Artist'],
            genres: [],
            year: '2024',
            status: 'ongoing',
            cover: null,
            chapters: ['1', '2', '3'].map((number) => ({
              id: number,
              title: number === '2' ? 'The big cup' : '',
              number,
              volume: '1',
              language: 'en',
              group: 'Fans',
              date: '2024-05-01',
              cover: null,
            })),
          };
        case 'plugin_download':
          return '/mock/library/Kaiju Cafe/Vol 1';
        case 'get_page_text':
          return {
            lang: 'eng',
            blocks: [
              {
                x: 0.5,
                y: 0.05,
                w: 0.3,
                h: 0.2,
                text: 'WHERE DID YOU\nHIDE THE MAP?',
              },
            ],
          };
        case 'get_text_coverage':
          return [];
        case 'search_text':
          return [
            {
              book_id: 'book:series-0-vol-2',
              page: 4,
              block: {
                x: 0,
                y: 0,
                w: 0.2,
                h: 0.1,
                text: 'WHERE DID YOU\nHIDE THE MAP?',
              },
            },
          ];
        case 'translate_text':
          return (a.texts as string[]).map((text) => `[${a.to}] ${text}`);
        case 'stats_get_year':
          return {
            year: a.year,
            years: [2026, 2025],
            secs: 512400,
            pages: 9412,
            finished: 143,
            new_series: 12,
            active_days: 201,
            longest_streak: 23,
            months: [40, 30, 55, 20, 60, 70, 90, 120, 50, 44, 38, 61].map(
              (n) => n * 760
            ),
            weekdays: [1, 2, 1, 3, 4, 9, 7],
            hours: Array.from({ length: 24 }, (_, h) => (h === 21 ? 9 : 1)),
            busiest_day: { date: '2026-08-15', secs: 16200 },
            longest_session_secs: 7200,
            top_series: [
              'Kaiju Cafe',
              'Saga',
              'Bone',
              'Monstress',
              'Akira',
            ].map((key, i) => ({ key, secs: 72000 - i * 12000 })),
            genres: [
              { key: 'Science fiction', count: 40 },
              { key: 'Fantasy', count: 22 },
            ],
            creators: [
              { key: 'Fiona Staples', count: 30 },
              { key: 'Jeff Smith', count: 9 },
            ],
            first_finished: { title: 'Saga 01', date: '2026-01-02' },
            last_finished: { title: 'Akira 06', date: '2026-12-20' },
            loved: ['Saga 01', 'Bone 04'],
          };
        case 'get_panels':
          return [
            { x: 0.04, y: 0.03, w: 0.44, h: 0.3 },
            { x: 0.52, y: 0.03, w: 0.44, h: 0.3 },
            { x: 0.04, y: 0.36, w: 0.92, h: 0.6 },
          ];
        case 'sync_auto':
          return a.enabled ?? true;
        case 'sync_now':
        case 'sync_stop':
          return null;
        case 'sync_start':
          return {
            device: {
              id: 'mock-phone',
              name: 'Phone',
              platform: 'ios',
              version: '3.0',
            },
            pin: '123456',
            port: 8080,
            addresses: [],
            discoverable: true,
          };
        case 'sync_peers':
          return mobile
            ? [
                {
                  id: 'mock-desktop',
                  name: 'Desktop',
                  platform: 'macos',
                  paired: true,
                  online: true,
                  addresses: ['127.0.0.1:8089'],
                  last_sync: null,
                },
              ]
            : [];
        case 'organizer_scan_folder':
          return [];
        case 'organizer_apply':
          return {
            processed: 0,
            success: 0,
            failures: [],
            backup_path: null,
            manifest_path: null,
          };
        case 'organizer_check_disk_space':
          return true;
        case 'path_exists':
          return true;
        case 'list_images_in_directory':
        case 'list_extracted_images':
          return Array.from({ length: PAGES_PER_BOOK }, (_, i) => pageName(i));
        case 'get_credential_definitions':
        case 'get_all_scan_paths':
        case 'jellyfin_list_servers':
        case 'jellyfin_get_resume':
        case 'jellyfin_offline_list':
          return [];
        case 'get_api_credentials':
          return {};
        case 'stats_get_overview':
          return stats();
        case 'get_progress':
          return { x: 0, of: 0, file: '' };
        case 'check_for_update':
          return null;
        case 'plugin:event|listen':
          return 0;
        default:
          return null;
      }
    },
    { shouldMockEvents: true }
  );

  const internals = (window as any).__TAURI_INTERNALS__;
  internals.convertFileSrc = (path: string) => {
    const match = /^(.*)\/page_(\d+)\.svg/.exec(path);
    return match ? `${pageUri(match[1], Number(match[2]))}#` : path;
  };
  console.info(`[mockTauri] ${flavor} mock active`);
}
