import * as React from 'react';
import { hasFilters, type ImageFilters } from './imageFilters.ts';
import type { FilterJob } from './imageFilters.worker.ts';
import type { ReaderPrefs } from './readerPrefs.ts';

const SAMPLE_EDGE = 360;
const BACKGROUND_TOLERANCE = 34;
const MIN_CONTENT_PIXELS = 2;
const PADDING = 0.006;
const MAX_CACHE = 10;

/** Larger pages are made smaller before a filter: phones run out of memory. */
const MAX_PIXELS = 8_000_000;
/** Sliders send many values: only the one they stop at is worth the work. */
const SETTLE_MS = 250;

/** What is done to a page before it is shown. */
export interface PageEdits extends ImageFilters {
  crop: boolean;
}

export const editsOf = (prefs: ReaderPrefs, crop: boolean): PageEdits => ({
  crop: crop && prefs.cropBorders,
  sharpen: prefs.sharpen,
  denoise: prefs.denoise,
  moire: prefs.moire,
});

const isEdited = (edits: PageEdits) => edits.crop || hasFilters(edits);
const keyOf = (src: string, e: PageEdits) =>
  `${Number(e.crop)}|${e.sharpen}|${e.denoise}|${e.moire}|${src}`;

const cache = new Map<string, string | null>();
const inflight = new Map<string, Promise<string | null>>();

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.crossOrigin = 'anonymous';
    image.onload = () => resolve(image);
    image.onerror = reject;
    image.src = src;
  });
}

interface Area {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The part of a page inside its margins, or null to keep all of it. */
function insideMargins(image: HTMLImageElement): Area | null {
  const width = image.naturalWidth;
  const height = image.naturalHeight;
  if (!width || !height) return null;

  const ratio = Math.min(1, SAMPLE_EDGE / Math.max(width, height));
  const sw = Math.max(1, Math.round(width * ratio));
  const sh = Math.max(1, Math.round(height * ratio));
  const sample = document.createElement('canvas');
  sample.width = sw;
  sample.height = sh;
  const context = sample.getContext('2d', { willReadFrequently: true });
  if (!context) return null;
  context.drawImage(image, 0, 0, sw, sh);
  const { data } = context.getImageData(0, 0, sw, sh);

  const corner = (x: number, y: number) => (y * sw + x) * 4;
  const corners = [
    corner(0, 0),
    corner(sw - 1, 0),
    corner(0, sh - 1),
    corner(sw - 1, sh - 1),
  ];
  const bg = [0, 1, 2].map(
    (channel) =>
      corners.reduce((sum, at) => sum + data[at + channel], 0) / corners.length
  );
  const isContent = (x: number, y: number) => {
    const at = corner(x, y);
    return (
      Math.max(
        Math.abs(data[at] - bg[0]),
        Math.abs(data[at + 1] - bg[1]),
        Math.abs(data[at + 2] - bg[2])
      ) > BACKGROUND_TOLERANCE
    );
  };

  const rowHasContent = (y: number) => {
    let hits = 0;
    for (let x = 0; x < sw; x++)
      if (isContent(x, y) && ++hits >= MIN_CONTENT_PIXELS) return true;
    return false;
  };
  const columnHasContent = (x: number) => {
    let hits = 0;
    for (let y = 0; y < sh; y++)
      if (isContent(x, y) && ++hits >= MIN_CONTENT_PIXELS) return true;
    return false;
  };

  let top = 0;
  while (top < sh && !rowHasContent(top)) top++;
  let bottom = sh - 1;
  while (bottom > top && !rowHasContent(bottom)) bottom--;
  let left = 0;
  while (left < sw && !columnHasContent(left)) left++;
  let right = sw - 1;
  while (right > left && !columnHasContent(right)) right--;
  if (top >= bottom || left >= right) return null;

  const pad = Math.round(Math.max(sw, sh) * PADDING);
  const x0 = Math.max(0, left - pad) / sw;
  const y0 = Math.max(0, top - pad) / sh;
  const x1 = Math.min(sw, right + 1 + pad) / sw;
  const y1 = Math.min(sh, bottom + 1 + pad) / sh;
  const keptArea = (x1 - x0) * (y1 - y0);
  if (keptArea > 0.96 || keptArea < 0.35) return null;

  return {
    x: Math.round(x0 * width),
    y: Math.round(y0 * height),
    width: Math.round((x1 - x0) * width),
    height: Math.round((y1 - y0) * height),
  };
}

let worker: Worker | null = null;
let lastJob = 0;
const waiting = new Map<
  number,
  { resolve: (pixels: Uint8ClampedArray) => void; reject: (e: Error) => void }
>();

/** Filters a page away from the screen's thread, which stays free to scroll. */
function filterAside(job: Omit<FilterJob, 'id'>): Promise<Uint8ClampedArray> {
  if (!worker) {
    worker = new Worker(new URL('./imageFilters.worker.ts', import.meta.url), {
      type: 'module',
    });
    worker.onmessage = ({ data }) => {
      waiting.get(data.id)?.resolve(data.pixels);
      waiting.delete(data.id);
    };
    worker.onerror = () => {
      waiting.forEach(({ reject }) => reject(new Error('Filtering failed')));
      waiting.clear();
      worker?.terminate();
      worker = null;
    };
  }
  const id = ++lastJob;
  return new Promise((resolve, reject) => {
    waiting.set(id, { resolve, reject });
    worker!.postMessage({ ...job, id }, [job.pixels.buffer as ArrayBuffer]);
  });
}

/** Address of the page once edited, or null when there is nothing to do. */
async function edit(src: string, edits: PageEdits): Promise<string | null> {
  const image = await loadImage(src);
  const inside = edits.crop ? insideMargins(image) : null;
  const filtered = hasFilters(edits);
  if (!inside && !filtered) return null;
  const area = inside ?? {
    x: 0,
    y: 0,
    width: image.naturalWidth,
    height: image.naturalHeight,
  };
  if (!area.width || !area.height) return null;
  const ratio = filtered
    ? Math.min(1, Math.sqrt(MAX_PIXELS / (area.width * area.height)))
    : 1;
  const out = document.createElement('canvas');
  out.width = Math.max(1, Math.round(area.width * ratio));
  out.height = Math.max(1, Math.round(area.height * ratio));
  const context = out.getContext('2d', { willReadFrequently: filtered });
  if (!context) return null;
  const { x, y, width, height } = area;
  context.imageSmoothingQuality = 'high';
  context.drawImage(image, x, y, width, height, 0, 0, out.width, out.height);
  if (filtered) {
    const page = context.getImageData(0, 0, out.width, out.height);
    const pixels = await filterAside({
      pixels: page.data,
      width: out.width,
      height: out.height,
      filters: {
        sharpen: edits.sharpen,
        denoise: edits.denoise,
        moire: edits.moire,
      },
    });
    const done = context.createImageData(out.width, out.height);
    done.data.set(pixels);
    context.putImageData(done, 0, 0);
  }
  const blob = await new Promise<Blob | null>((resolve) =>
    out.toBlob(resolve, 'image/jpeg', 0.92)
  );
  return blob ? URL.createObjectURL(blob) : null;
}

function remember(key: string, value: string | null) {
  cache.set(key, value);
  while (cache.size > MAX_CACHE) {
    const [oldest, url] = cache.entries().next().value as [
      string,
      string | null,
    ];
    cache.delete(oldest);
    if (url) URL.revokeObjectURL(url);
  }
}

/** Gets a page ready before it is turned to. */
export function prefetchPage(src: string | null | undefined, edits: PageEdits) {
  if (!src) return;
  if (!isEdited(edits)) new Image().src = src;
  else if (!cache.has(keyOf(src, edits))) ensureEdited(src, edits);
}

function ensureEdited(src: string, edits: PageEdits): Promise<string | null> {
  const key = keyOf(src, edits);
  let task = inflight.get(key);
  if (!task) {
    task = edit(src, edits)
      .catch(() => null)
      .then((url) => {
        remember(key, url);
        inflight.delete(key);
        return url;
      });
    inflight.set(key, task);
  }
  return task;
}

/** The edits, once they have stopped changing. */
export function useSettled(edits: PageEdits): PageEdits {
  const { crop, sharpen, denoise, moire } = edits;
  const [settled, setSettled] = React.useState(edits);
  React.useEffect(() => {
    const timer = window.setTimeout(
      () => setSettled({ crop, sharpen, denoise, moire }),
      SETTLE_MS
    );
    return () => window.clearTimeout(timer);
  }, [crop, sharpen, denoise, moire]);
  return settled;
}

/** A page as it has to be shown: the original until the edits are done. */
export function usePageImage(
  src: string | null | undefined,
  edits: PageEdits
): string | null {
  const [, force] = React.useReducer((n: number) => n + 1, 0);
  const key = src && isEdited(edits) ? keyOf(src, edits) : null;

  React.useEffect(() => {
    if (!key || !src || cache.has(key)) return;
    let alive = true;
    ensureEdited(src, edits).then(() => alive && force());
    return () => {
      alive = false;
    };
    // The key says all there is to know about the edits.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  if (!src) return null;
  return (key && cache.get(key)) || src;
}

/** What a page scrolls in: margins around the screen only count from there. */
function scrollerOf(element: HTMLElement): HTMLElement | null {
  let parent = element.parentElement;
  while (parent && parent !== document.body) {
    if (/auto|scroll/.test(getComputedStyle(parent).overflowY)) return parent;
    parent = parent.parentElement;
  }
  return null;
}

/**
 * For pages one under the other: only those near the screen are edited, and
 * each keeps its own copy, since many can be on screen at once.
 */
export function useNearbyPageImage(
  image: React.RefObject<HTMLImageElement | null>,
  src: string,
  edits: PageEdits
): string {
  const [near, setNear] = React.useState(false);
  const [done, setDone] = React.useState<{ key: string; url: string }>();
  // Margins are what keeps the pages of a strip aligned.
  const filters = { ...edits, crop: false };
  const key = near && hasFilters(filters) ? keyOf(src, filters) : null;

  React.useEffect(() => {
    if (!image.current) return;
    const observer = new IntersectionObserver(
      ([entry]) => setNear(entry.isIntersecting),
      { root: scrollerOf(image.current), rootMargin: '150% 0px' }
    );
    observer.observe(image.current);
    return () => observer.disconnect();
  }, [image]);

  React.useEffect(() => {
    if (!key) return;
    let alive = true;
    let made: string | null = null;
    edit(src, filters).then(
      (url) => {
        made = url;
        if (alive && url) setDone({ key, url });
        else if (url) URL.revokeObjectURL(url);
      },
      () => {}
    );
    return () => {
      alive = false;
      if (made) URL.revokeObjectURL(made);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  return key && done?.key === key ? done.url : src;
}
