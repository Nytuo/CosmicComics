/**
 * Finds the bubbles and captions of a page: bright patches with dark marks in
 * them. Reading each on its own works far better than reading a whole drawing,
 * and tells what was said where.
 */

export interface Area {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const BRIGHT = 185;
const DARK = 110;
/** Shares of the page. */
const SMALLEST = 0.0006;
const LARGEST = 0.25;
/** Share of its rectangle a bubble covers: an oval covers 0.78. */
const FULL = 0.5;
const MOST = 80;

/** `gray` holds the brightness of each pixel, `width` × `height`. */
export function findBubbles(
  gray: Uint8Array | Uint8ClampedArray,
  width: number,
  height: number
): Area[] {
  const seen = new Uint8Array(width * height);
  const stack = new Int32Array(width * height);
  const page = width * height;
  const found: Area[] = [];

  for (let start = 0; start < page; start++) {
    if (seen[start] || gray[start] < BRIGHT) continue;
    let left = width;
    let right = 0;
    let top = height;
    let bottom = 0;
    let bright = 0;
    let depth = 0;
    stack[depth++] = start;
    seen[start] = 1;
    while (depth > 0) {
      const at = stack[--depth];
      const x = at % width;
      const y = (at - x) / width;
      bright++;
      if (x < left) left = x;
      if (x > right) right = x;
      if (y < top) top = y;
      if (y > bottom) bottom = y;
      const visit = (next: number) => {
        if (seen[next] || gray[next] < BRIGHT) return;
        seen[next] = 1;
        stack[depth++] = next;
      };
      if (x > 0) visit(at - 1);
      if (x < width - 1) visit(at + 1);
      if (y > 0) visit(at - width);
      if (y < height - 1) visit(at + width);
    }

    const w = right - left + 1;
    const h = bottom - top + 1;
    const area = w * h;
    if (area < page * SMALLEST || area > page * LARGEST) continue;
    // The gutters and the margins.
    if (w > width * 0.95 || h > height * 0.95) continue;
    if (w < 10 || h < 8) continue;

    let dark = 0;
    for (let y = top; y <= bottom; y++) {
      for (let x = left; x <= right; x++) {
        if (gray[y * width + x] < DARK) dark++;
      }
    }
    if (bright < area * FULL) continue;
    // Letters take some room, and leave most of it.
    if (dark < area * 0.015 || dark > area * 0.5) continue;
    found.push({ x: left, y: top, w, h });
  }

  // What is inside a larger one, like the hole of an O, is part of it.
  const kept = found.filter(
    (a) =>
      !found.some(
        (b) =>
          b !== a &&
          b.w * b.h > a.w * a.h &&
          a.x >= b.x &&
          a.y >= b.y &&
          a.x + a.w <= b.x + b.w &&
          a.y + a.h <= b.y + b.h
      )
  );
  return kept
    .sort((a, b) => b.w * b.h - a.w * a.h)
    .slice(0, MOST)
    .sort((a, b) => a.y - b.y || a.x - b.x);
}
