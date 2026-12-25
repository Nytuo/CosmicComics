import { invoke } from '@tauri-apps/api/core';

/** Looking after a library: its backups and its duplicates. */

export interface Backup {
  name: string;
  made_at: string;
  version: string;
  size: number;
  /** How many records of each kind it holds. */
  counts: Record<string, number>;
  /** Where its libraries were. */
  folders: string[];
}

export interface MovedFolder {
  from: string;
  to: string;
}

export interface DuplicateGroup {
  /** The same file. Otherwise, the same issue of a series. */
  identical: boolean;
  books: { id: string; file: string; size: number }[];
}

export interface RepeatedPage {
  key: string;
  preview: string;
  places: { id: string; page: number }[];
}

export interface Duplicates {
  running: boolean;
  done: number;
  total: number;
  searched_at: string | null;
  groups: DuplicateGroup[];
  pages: RepeatedPage[];
}

export interface Cleaned {
  changed: number;
  errors: string[];
}

type Call = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

/** For this device, or for the server `call` talks to. */
export const careApi = (call: Call = invoke) => ({
  backups: () => call<Backup[]>('list_backups'),
  backup: () => call<Backup>('create_backup'),
  restore: (name: string, replace: boolean, moved: MovedFolder[]) =>
    call<Backup>('restore_backup', { name, replace, moved }),
  deleteBackup: (name: string) => call<void>('delete_backup', { name }),
  findDuplicates: () => call<void>('find_duplicates'),
  duplicates: () => call<Duplicates>('get_duplicates'),
  removeDuplicates: (keep: string, remove: string[]) =>
    call<Cleaned>('remove_duplicates', { keep, remove }),
  removePages: (keys: string[]) =>
    call<Cleaned>('remove_repeated_pages', { keys }),
});

export type CareApi = ReturnType<typeof careApi>;

/** Copies a backup where the user wants. False when they changed their mind. */
export const saveBackupAs = (name: string) =>
  invoke<boolean>('save_backup_as', { name });

export const importBackup = async (file: File) =>
  invoke<Backup>('import_backup', new Uint8Array(await file.arrayBuffer()));
