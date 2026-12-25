import type { Rendition } from 'epubjs';

const KEY = 'epub.settings';
const STYLE_ID = 'cosmic-reader';

export type ThemeName = 'light' | 'sepia' | 'dark' | 'black';
export type FontName = 'original' | 'serif' | 'sans' | 'mono';

export interface EpubSettings {
  fontSize: number;
  font: FontName;
  /** 0 keeps what the book says. */
  lineHeight: number;
  /** Share of the width left empty on each side, in percent. */
  margin: number;
  justify: boolean;
  theme: ThemeName;
  scroll: boolean;
  twoColumns: boolean;
}

export const LIMITS = {
  fontSize: { min: 70, max: 250, step: 10 },
  lineHeight: { min: 0, max: 2.4, step: 0.2 },
  margin: { min: 0, max: 30, step: 2 },
} as const;

export const THEMES: Record<
  ThemeName,
  { bg: string; fg: string; link: string }
> = {
  light: { bg: '#ffffff', fg: '#1a1a1a', link: '#1d5fb8' },
  sepia: { bg: '#f4ecd8', fg: '#4a3a2c', link: '#8a4b16' },
  dark: { bg: '#121212', fg: '#dcdcdc', link: '#8ab4f8' },
  black: { bg: '#000000', fg: '#b8b8b8', link: '#8ab4f8' },
};

export const FONTS: Record<FontName, string> = {
  original: '',
  serif: '"Iowan Old Style", Palatino, Charter, "Noto Serif", Georgia, serif',
  sans: 'system-ui, "Segoe UI", Roboto, "Noto Sans", Verdana, sans-serif',
  mono: 'ui-monospace, Menlo, Consolas, "Noto Sans Mono", monospace',
};

const DEFAULTS: EpubSettings = {
  fontSize: 110,
  font: 'original',
  lineHeight: 0,
  margin: 6,
  justify: false,
  theme: 'dark',
  scroll: false,
  twoColumns: true,
};

const within = (value: unknown, { min, max }: { min: number; max: number }) =>
  typeof value === 'number' && value >= min && value <= max;

export function loadSettings(): EpubSettings {
  let saved: Partial<EpubSettings>;
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? '{}') ?? {};
  } catch {
    saved = {};
  }
  const settings = { ...DEFAULTS, ...saved };
  for (const name of ['fontSize', 'lineHeight', 'margin'] as const) {
    if (!within(settings[name], LIMITS[name])) settings[name] = DEFAULTS[name];
  }
  if (!(settings.theme in THEMES)) settings.theme = DEFAULTS.theme;
  if (!(settings.font in FONTS)) settings.font = DEFAULTS.font;
  return settings;
}

export const saveSettings = (settings: EpubSettings) =>
  localStorage.setItem(KEY, JSON.stringify(settings));

/** Books style every paragraph themselves, so the reader's choice insists. */
function sheet(s: EpubSettings): string {
  const { bg, fg, link } = THEMES[s.theme];
  const text = 'body, p, li, blockquote, dd, dt, td, th, div, span, section';
  return [
    `html, body { background: ${bg} !important; }`,
    `body { font-size: ${s.fontSize}% !important; }`,
    `${text}, h1, h2, h3, h4, h5, h6 { color: ${fg} !important; background-color: transparent !important; }`,
    `a, a * { color: ${link} !important; }`,
    `::selection { background: ${link}; color: ${bg}; }`,
    FONTS[s.font] &&
      `${text}, h1, h2, h3, h4, h5, h6 { font-family: ${FONTS[s.font]} !important; }`,
    s.lineHeight > 0 &&
      `body, p, li, blockquote, dd { line-height: ${s.lineHeight} !important; }`,
    s.justify &&
      'p, li, blockquote { text-align: justify !important; hyphens: auto !important; -webkit-hyphens: auto !important; }',
    'img, svg { max-width: 100% !important; }',
  ]
    .filter(Boolean)
    .join('\n');
}

export function styleDocument(doc: Document, settings: EpubSettings) {
  let style = doc.getElementById(STYLE_ID);
  if (!style) {
    style = doc.createElement('style');
    style.id = STYLE_ID;
    (doc.head ?? doc.documentElement).appendChild(style);
  }
  style.textContent = sheet(settings);
}

/** Restyles what is on screen and lays it out again, at the same place. */
export function applySettings(
  view: Rendition,
  settings: EpubSettings,
  previous: EpubSettings
) {
  for (const contents of view.getContents() as unknown as {
    document: Document;
  }[]) {
    styleDocument(contents.document, settings);
  }
  if (settings.scroll !== previous.scroll) {
    view.flow(settings.scroll ? 'scrolled-doc' : 'paginated');
  }
  if (settings.twoColumns !== previous.twoColumns) {
    view.spread(settings.twoColumns ? 'auto' : 'none');
  }
  const moved = (
    ['fontSize', 'font', 'lineHeight', 'justify', 'twoColumns'] as const
  ).some((name) => settings[name] !== previous[name]);
  const place = (view as unknown as { location?: { start: { cfi: string } } })
    .location?.start.cfi;
  if (moved && place) view.display(place);
}
