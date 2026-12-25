import { isIncognito } from '@/lib/incognito';

/** Where the reader stopped in books that no library knows. */

const KEY = 'file.positions';
const MAX_FILES = 200;

const read = (): [string, number][] => {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return Array.isArray(saved) ? saved : [];
  } catch {
    return [];
  }
};

export const lastPageOf = (path: string): number =>
  read().find(([known]) => known === path)?.[1] ?? 0;

export function rememberPage(path: string, page: number, lastIndex: number) {
  if (isIncognito()) return;
  const others = read().filter(([known]) => known !== path);
  // A finished book starts over the next time.
  const next: [string, number] = [path, page >= lastIndex ? 0 : page];
  localStorage.setItem(
    KEY,
    JSON.stringify([next, ...others].slice(0, MAX_FILES))
  );
}
