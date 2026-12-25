/** How much of each filter, from 0 (off) to 100. */
export interface ImageFilters {
  sharpen: number;
  denoise: number;
  /** Against the patterns that printed dots make on a screen. */
  moire: number;
}

/** Red, green, blue and opacity of each point, one after the other. */
type Pixels = Uint8ClampedArray;

const SHARPEN_RADIUS = 1.2;
const SHARPEN_MOST = 1.5;
const MOIRE_WIDEST = 2;

/** A blur, first along the lines and then along the columns. */
function blur(from: Pixels, width: number, height: number, sigma: number) {
  const radius = Math.max(1, Math.ceil(sigma * 2.5));
  const weights: number[] = [];
  for (let i = -radius; i <= radius; i++) {
    weights.push(Math.exp(-(i * i) / (2 * sigma * sigma)));
  }
  const total = weights.reduce((sum, w) => sum + w, 0);
  const pass = (
    source: Pixels,
    along: number,
    across: number,
    step: number
  ) => {
    const out = new Uint8ClampedArray(source.length);
    const jump = step === 4 ? width * 4 : 4;
    for (let line = 0; line < across; line++) {
      for (let at = 0; at < along; at++) {
        const point = line * jump + at * step;
        let r = 0;
        let g = 0;
        let b = 0;
        for (let i = -radius; i <= radius; i++) {
          // The edge goes on beyond the page.
          const near = Math.min(along - 1, Math.max(0, at + i));
          const p = line * jump + near * step;
          const w = weights[i + radius];
          r += source[p] * w;
          g += source[p + 1] * w;
          b += source[p + 2] * w;
        }
        out[point] = r / total;
        out[point + 1] = g / total;
        out[point + 2] = b / total;
        out[point + 3] = source[point + 3];
      }
    }
    return out;
  };
  const lines = pass(from, width, height, 4);
  return pass(lines, height, width, width * 4);
}

// Puts the middle one of nine values in the middle, with the fewest exchanges.
const EXCHANGES = [
  1, 2, 4, 5, 7, 8, 0, 1, 3, 4, 6, 7, 1, 2, 4, 5, 7, 8, 0, 3, 5, 8, 4, 7, 3, 6,
  1, 4, 2, 5, 4, 7, 4, 2, 6, 4, 4, 2,
];

/** Each point becomes the middle value around it: specks go, edges stay. */
function median(from: Pixels, width: number, height: number, amount: number) {
  const out = new Uint8ClampedArray(from);
  const around = new Uint8Array(9);
  for (let y = 1; y < height - 1; y++) {
    for (let x = 1; x < width - 1; x++) {
      const point = (y * width + x) * 4;
      for (let channel = 0; channel < 3; channel++) {
        let n = 0;
        for (let dy = -1; dy <= 1; dy++) {
          const p = point + channel + dy * width * 4;
          around[n++] = from[p - 4];
          around[n++] = from[p];
          around[n++] = from[p + 4];
        }
        for (let i = 0; i < EXCHANGES.length; i += 2) {
          const a = around[EXCHANGES[i]];
          const b = around[EXCHANGES[i + 1]];
          if (a > b) {
            around[EXCHANGES[i]] = b;
            around[EXCHANGES[i + 1]] = a;
          }
        }
        const own = from[point + channel];
        out[point + channel] = own + (around[4] - own) * amount;
      }
    }
  }
  return out;
}

export const hasFilters = (f: ImageFilters) =>
  f.sharpen > 0 || f.denoise > 0 || f.moire > 0;

export function filterPixels(
  pixels: Pixels,
  width: number,
  height: number,
  { sharpen, denoise, moire }: ImageFilters
): Pixels {
  let out = pixels;
  if (moire > 0) {
    out = blur(out, width, height, 0.4 + (moire / 100) * (MOIRE_WIDEST - 0.4));
  }
  if (denoise > 0) out = median(out, width, height, denoise / 100);
  // Last, not to sharpen what the others take away.
  if (sharpen > 0) {
    const soft = blur(out, width, height, SHARPEN_RADIUS);
    const amount = (sharpen / 100) * SHARPEN_MOST;
    const sharp = new Uint8ClampedArray(out);
    for (let i = 0; i < sharp.length; i++) {
      if (i % 4 !== 3) sharp[i] = out[i] + (out[i] - soft[i]) * amount;
    }
    out = sharp;
  }
  return out;
}
