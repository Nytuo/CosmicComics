import { invoke } from '@tauri-apps/api/core';
import { IS_WEB } from '@/lib/platform.tsx';

const SEEN = 'data.dir';
const APP = /^(.*\/Containers\/Data\/Application\/)[0-9A-F-]{36}(\/.*)$/i;

const escaped = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** `text` with the paths of the app's old folders replaced by the new one. */
export function followed(text: string, dataDir: string): string {
  const parts = APP.exec(dataDir.replace(/^\/private/, ''));
  if (!parts) return text;
  const old = new RegExp(
    `(?:/private)?${escaped(parts[1])}[0-9A-F-]{36}${escaped(parts[2])}(?=/|"|$)`,
    'gi'
  );
  return text.replace(old, () => dataDir);
}

/**
 * iOS may move the app's folder at an update. The library follows by itself
 * (see moved_folder_service.rs); this does it for what the screens keep, such
 * as the place reached in an EPUB.
 */
export async function followMovedFolder() {
  if (IS_WEB) return;
  try {
    const dataDir = await invoke<string>('get_base_path');
    if (!APP.test(dataDir) || localStorage.getItem(SEEN) === dataDir) return;
    for (const key of Object.keys(localStorage)) {
      const value = localStorage.getItem(key) ?? '';
      const newKey = followed(key, dataDir);
      const newValue = followed(value, dataDir);
      if (newKey !== key) {
        localStorage.removeItem(key);
        // What was read since the move is more recent.
        if (localStorage.getItem(newKey) === null)
          localStorage.setItem(newKey, newValue);
      } else if (newValue !== value) localStorage.setItem(key, newValue);
    }
    localStorage.setItem(SEEN, dataDir);
  } catch (e) {
    console.warn('Could not follow the folder of the app:', e);
  }
}
