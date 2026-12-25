import { invoke } from '@/lib/backend';

/** A bubble or a caption. The place is in shares of the page. */
export interface TextBlock {
  x: number;
  y: number;
  w: number;
  h: number;
  text: string;
}

export interface PageText {
  lang: string;
  blocks: TextBlock[];
}

export interface TextMatch {
  book_id: string;
  page: number;
  block: TextBlock;
}

export const getPageText = (
  bookId: string,
  page: number
): Promise<PageText | null> => invoke('get_page_text', { bookId, page });

export const savePageText = (
  bookId: string,
  page: number,
  text: PageText
): Promise<void> => invoke('save_page_text', { bookId, page, text });

/** The pages already read, for each book. */
export const getTextCoverage = (): Promise<
  { book_id: string; pages: number[] }[]
> => invoke('get_text_coverage');

export const searchText = (query: string): Promise<TextMatch[]> =>
  invoke('search_text', { query });

const DOWNLOAD_LIMIT_MS = 90_000;

/** The browser's own translator, where there is one: nothing leaves the device. */
interface DeviceTranslator {
  translate: (text: string) => Promise<string>;
}
interface DeviceTranslators {
  availability: (pair: object) => Promise<string>;
  create: (pair: object) => Promise<DeviceTranslator>;
}

async function onDevice(
  translators: DeviceTranslators,
  texts: string[],
  pair: object
): Promise<string[]> {
  const translator = await translators.create(pair);
  const done: string[] = [];
  for (const text of texts) done.push(await translator.translate(text));
  return done;
}

/** Translates to `to`. `from` helps the device's own translator. */
export async function translate(
  texts: string[],
  from: string,
  to: string
): Promise<string[]> {
  if (from === to) return texts;
  const device = (globalThis as { Translator?: DeviceTranslators }).Translator;
  const pair = { sourceLanguage: from, targetLanguage: to };
  // Some webviews have a translator that never answers.
  const state = await Promise.race([
    device?.availability(pair).catch(() => 'unavailable'),
    new Promise<string>((resolve) =>
      window.setTimeout(resolve, 1500, 'unavailable')
    ),
  ]);
  if (device && state === 'available') {
    try {
      return await onDevice(device, texts, pair);
    } catch (e) {
      console.warn('The translator of this device failed:', e);
    }
  }
  try {
    return await invoke<string[]>('translate_text', { texts, to });
  } catch (e) {
    if (!device || (state !== 'downloadable' && state !== 'downloading')) {
      throw e;
    }
    // No service: the device can learn this language, which takes a while and
    // may never end.
    return Promise.race([
      onDevice(device, texts, pair),
      new Promise<never>((_, reject) =>
        window.setTimeout(() => reject(e), DOWNLOAD_LIMIT_MS)
      ),
    ]);
  }
}
