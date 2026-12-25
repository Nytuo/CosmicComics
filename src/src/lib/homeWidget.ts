import { invoke } from '@tauri-apps/api/core';
import type { TFunction } from 'i18next';
import i18n from 'i18next';
import { getAllBooks } from '@/API/TauriAPI';
import type { DisplayBook } from '@/interfaces/IDisplayBook.ts';
import { looksMobile } from '@/hooks/use-platform.ts';
import { IS_WEB } from '@/lib/platform.tsx';
import { jellyfinRef } from '@/API/jellyfinLibrary.ts';
import { lastFirst } from '@/lib/lastBook.ts';
import { isIncognito } from '@/lib/incognito.ts';
import { resolveImageUrl } from '@/utils/imageUrl.ts';

const MOST_BOOKS = 4;
const COVER_WIDTH = 240;
const SETTLE_MS = 2000;

/** A small JPEG of a cover, in base64, or nothing if it cannot be read. */
async function smallCover(url: string | undefined): Promise<string> {
  if (!url) return '';
  try {
    const image = new Image();
    image.crossOrigin = 'anonymous';
    image.src = url;
    await image.decode();
    const canvas = document.createElement('canvas');
    const ratio = Math.min(1, COVER_WIDTH / image.naturalWidth);
    canvas.width = Math.round(image.naturalWidth * ratio);
    canvas.height = Math.round(image.naturalHeight * ratio);
    canvas
      .getContext('2d')!
      .drawImage(image, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL('image/jpeg', 0.8).split(',')[1] ?? '';
  } catch {
    return '';
  }
}

let last = '';
let timer = 0;

/** Moves the widget on with the book read, once its pages stop being turned. */
export function widgetAfterReading() {
  if (IS_WEB || !looksMobile || isIncognito()) return;
  window.clearTimeout(timer);
  timer = window.setTimeout(async () => {
    const books = await getAllBooks().catch(() => null);
    if (books)
      await updateHomeWidget(
        books.filter((b) => b.reading),
        i18n.t
      );
  }, SETTLE_MS);
}

/** Shows the books being read on the home screen of phones. */
export async function updateHomeWidget(reading: DisplayBook[], t: TFunction) {
  // Nothing read incognito gets there, and what was there stays as it is.
  if (IS_WEB || !looksMobile || isIncognito()) return;
  // Only the app itself can open books of Jellyfin.
  const books = lastFirst(reading)
    .filter((b) => b.path && !jellyfinRef(b))
    .slice(0, MOST_BOOKS);
  const items = books.map((book) => ({
    id: book.id,
    title: book.title,
    place: t('nav_page_of', {
      page: (book.reading_progress?.last_page ?? 0) + 1,
      total: book.page_count || book.reading_progress?.page_count,
    }),
    percent: Math.min(
      100,
      Math.max(0, Math.round(book.reading_progress?.percentage ?? 0))
    ),
    path: book.path,
    cover: '',
  }));
  const next = JSON.stringify(items);
  if (next === last) return;
  last = next;
  const covers = await Promise.all(
    books.map((book) => smallCover(resolveImageUrl(book.cover_url)))
  );
  items.forEach((item, i) => (item.cover = covers[i]));
  const widget = {
    heading: t('continue_reading'),
    empty: t('widget_empty'),
    items,
  };
  await invoke('set_widget', { widget }).catch(() => (last = ''));
}
