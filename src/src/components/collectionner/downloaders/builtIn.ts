/** A downloader that is part of the app. It can be hidden, not removed. */
export interface BuiltIn {
  id: string;
  name: string;
}

export const BUILT_IN: BuiltIn[] = [
  { id: 'marvel', name: 'Marvel Unlimited' },
  { id: 'getcomics', name: 'GetComics' },
  { id: 'dc', name: 'DC Infinite' },
  { id: 'viz', name: 'VIZ Media' },
];

const HIDDEN_KEY = 'downloaders.hidden';

export function hiddenBuiltIns(): string[] {
  try {
    const ids: unknown = JSON.parse(localStorage.getItem(HIDDEN_KEY) ?? '[]');
    return Array.isArray(ids) ? ids : [];
  } catch {
    return [];
  }
}

export const saveHiddenBuiltIns = (ids: string[]) =>
  localStorage.setItem(HIDDEN_KEY, JSON.stringify(ids));
