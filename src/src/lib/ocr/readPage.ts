import type { PSM, Worker } from 'tesseract.js';
import type { PageText, TextBlock } from '@/API/TextAPI';
import { BRIGHT, findBubbles, type Area } from './bubbles.ts';

export interface OcrLanguage {
  /** Name of the language data. */
  id: string;
  /** Name translators know it by. */
  code: string;
  vertical?: boolean;
}

export const OCR_LANGUAGES: OcrLanguage[] = [
  { id: 'eng', code: 'en' },
  { id: 'jpn_vert', code: 'ja', vertical: true },
  { id: 'fra', code: 'fr' },
  { id: 'deu', code: 'de' },
  { id: 'spa', code: 'es' },
  { id: 'ita', code: 'it' },
  { id: 'por', code: 'pt' },
  { id: 'nld', code: 'nl' },
  { id: 'pol', code: 'pl' },
  { id: 'rus', code: 'ru' },
  { id: 'kor', code: 'ko' },
  { id: 'chi_sim', code: 'zh' },
  { id: 'chi_tra', code: 'zh-Hant' },
];

const LANGUAGE_KEY = 'ocr.language';
export const savedLanguage = () =>
  localStorage.getItem(LANGUAGE_KEY) ?? OCR_LANGUAGES[0].id;
export const saveLanguage = (id: string) =>
  localStorage.setItem(LANGUAGE_KEY, id);
export const languageOf = (id: string) =>
  OCR_LANGUAGES.find((l) => l.id === id) ?? OCR_LANGUAGES[0];
export const languageName = (code: string, locale: string) => {
  try {
    return new Intl.DisplayNames([locale], { type: 'language' }).of(code);
  } catch {
    return code;
  }
};

/** Longest side of the copy bubbles are looked for in. */
const SEARCH_EDGE = 1000;
/** Height the letters of a page are brought to: about 30 pixels. */
const READ_EDGE = 2800;
const MAX_SCALE = 3;
const MARGIN = 12;
const LEAST_SURE = 45;

let worker: { lang: string; ready: Promise<Worker> } | null = null;

async function start(lang: string): Promise<Worker> {
  const [{ createWorker, OEM }, script, simd, plain] = await Promise.all([
    import('tesseract.js'),
    import('tesseract.js/dist/worker.min.js?url'),
    import('tesseract.js-core/tesseract-core-simd-lstm.wasm.js?url'),
    import('tesseract.js-core/tesseract-core-lstm.wasm.js?url'),
  ]);
  // The smallest module that uses SIMD: old iPhones refuse it.
  const hasSimd = WebAssembly.validate(
    new Uint8Array([
      0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10,
      1, 8, 0, 65, 0, 253, 15, 253, 98, 11,
    ])
  );
  const address = (file: string) => new URL(file, location.href).href;
  const created = await createWorker(lang, OEM.LSTM_ONLY, {
    workerPath: address(script.default),
    corePath: address((hasSimd ? simd : plain).default),
    workerBlobURL: false,
  });
  await created.setParameters({
    // One block of text, by lines or by columns.
    tessedit_pageseg_mode: (languageOf(lang).vertical ? '5' : '6') as PSM,
    user_defined_dpi: '300',
  });
  return created;
}

/** The first use of a language downloads its data, kept afterwards. */
function reader(lang: string): Promise<Worker> {
  if (worker?.lang === lang) return worker.ready;
  void stopReading();
  const mine = { lang, ready: start(lang) };
  worker = mine;
  mine.ready.catch(() => {
    if (worker === mine) worker = null;
  });
  return mine.ready;
}

/** Frees the memory reading takes. */
export async function stopReading() {
  const old = worker;
  worker = null;
  await old?.ready.then((w) => w.terminate()).catch(() => {});
}

function canvasOf(width: number, height: number) {
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(width));
  canvas.height = Math.max(1, Math.round(height));
  const context = canvas.getContext('2d', { willReadFrequently: true });
  if (!context) throw new Error('Canvas is not available');
  return { canvas, context };
}

function grayOf(data: Uint8ClampedArray) {
  const gray = new Uint8Array(data.length / 4);
  for (let i = 0; i < gray.length; i++) {
    const at = i * 4;
    gray[i] = 0.299 * data[at] + 0.587 * data[at + 1] + 0.114 * data[at + 2];
  }
  return gray;
}

/** Calls `visit` for the neighbours of every pixel on the stack, as it grows. */
function spread(
  stack: number[],
  width: number,
  length: number,
  visit: (at: number) => void
) {
  while (stack.length > 0) {
    const at = stack.pop()!;
    const x = at % width;
    if (x > 0) visit(at - 1);
    if (x < width - 1) visit(at + 1);
    if (at >= width) visit(at - width);
    if (at < length - width) visit(at + width);
  }
}

/** Marks the largest bright patch inside the margin: the white of the bubble. */
function largestPatch(gray: Uint8Array, width: number, height: number) {
  const marks = new Int32Array(gray.length);
  const inside = (at: number) => {
    const x = at % width;
    const y = (at - x) / width;
    return (
      x >= MARGIN && x < width - MARGIN && y >= MARGIN && y < height - MARGIN
    );
  };
  let [mark, best, most] = [0, 0, 0];
  for (let start = 0; start < gray.length; start++) {
    if (marks[start] || gray[start] < BRIGHT || !inside(start)) continue;
    mark++;
    let size = 0;
    const stack: number[] = [];
    const visit = (at: number) => {
      if (marks[at] || gray[at] < BRIGHT || !inside(at)) return;
      marks[at] = mark;
      size++;
      stack.push(at);
    };
    visit(start);
    spread(stack, width, gray.length, visit);
    if (size > most) [best, most] = [mark, size];
  }
  return Uint8Array.from(marks, (m) => (m === best ? 1 : 0));
}

/** A bubble alone on white: what surrounds it would be read as letters. */
function cut(image: ImageBitmap, area: Area, shrink: number) {
  const x = area.x / shrink;
  const y = area.y / shrink;
  const w = area.w / shrink;
  const h = area.h / shrink;
  const scale = Math.min(
    MAX_SCALE,
    Math.max(1, READ_EDGE / Math.max(image.width, image.height))
  );
  const { canvas, context } = canvasOf(
    w * scale + MARGIN * 2,
    h * scale + MARGIN * 2
  );
  context.fillStyle = '#fff';
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.drawImage(image, x, y, w, h, MARGIN, MARGIN, w * scale, h * scale);

  const pixels = context.getImageData(0, 0, canvas.width, canvas.height);
  const gray = grayOf(pixels.data);
  const { width, height } = canvas;
  const patch = largestPatch(gray, width, height);
  // Outside the bubble: all that is reached from the edge without crossing its
  // white. A pale sky would pass for a part of it if only darkness counted.
  const outside = new Uint8Array(gray.length);
  const stack: number[] = [];
  const visit = (at: number) => {
    if (outside[at] || patch[at]) return;
    outside[at] = 1;
    stack.push(at);
  };
  for (let i = MARGIN; i < width - MARGIN; i++) {
    visit(MARGIN * width + i);
    visit((height - MARGIN - 1) * width + i);
  }
  for (let i = MARGIN; i < height - MARGIN; i++) {
    visit(i * width + MARGIN);
    visit(i * width + width - MARGIN - 1);
  }
  spread(stack, width, gray.length, visit);
  for (let i = 0; i < gray.length; i++) {
    const value = outside[i] ? 255 : gray[i];
    pixels.data.set([value, value, value, 255], i * 4);
  }
  context.putImageData(pixels, 0, 0);
  return canvas;
}

/** Reads what is said on a page, on this device. */
export async function readPage(
  picture: Blob,
  lang: string,
  /** To stop between two bubbles. */
  signal?: AbortSignal
): Promise<PageText> {
  const image = await createImageBitmap(picture);
  try {
    const shrink = Math.min(
      1,
      SEARCH_EDGE / Math.max(image.width, image.height)
    );
    const { canvas, context } = canvasOf(
      image.width * shrink,
      image.height * shrink
    );
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    const { width, height } = canvas;
    const { data } = context.getImageData(0, 0, width, height);
    const areas = findBubbles(grayOf(data), width, height);
    const blocks: TextBlock[] = [];
    if (areas.length > 0) {
      const read = await reader(lang);
      for (const area of areas) {
        signal?.throwIfAborted();
        const { data: found } = await read.recognize(cut(image, area, shrink));
        // Bold capitals: an I looks like a bar, which nobody says.
        const text = found.text.trim().replaceAll('|', 'I');
        // A window or a cloud, taken for a bubble.
        if (found.confidence < LEAST_SURE || !/\p{L}/u.test(text)) continue;
        blocks.push({
          x: area.x / width,
          y: area.y / height,
          w: area.w / width,
          h: area.h / height,
          text,
        });
      }
    }
    return { lang, blocks };
  } finally {
    image.close();
  }
}
