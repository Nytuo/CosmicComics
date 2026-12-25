import { convertFileSrc, invoke } from '@/lib/backend';
import * as TauriAPI from '@/API/TauriAPI';

export interface BookImages {
  count: number;
  load: (page: number) => Promise<Blob>;
}

export async function fetchPicture(address: string): Promise<Blob> {
  const response = await fetch(address);
  if (!response.ok) throw new Error(`Page not available (${response.status})`);
  return response.blob();
}

/** The pages of a book, without opening it in the reader. */
export async function imagesOf(path: string): Promise<BookImages> {
  if (await TauriAPI.isDirectory(path)) {
    const files = await TauriAPI.listImagesInDirectory(`${path}/`);
    return {
      count: files.length,
      load: (page) => fetchPicture(convertFileSrc(`${path}/${files[page]}`)),
    };
  }
  const count = await invoke<number>('count_book_pages', { path });
  return {
    count,
    load: async (page) =>
      new Blob([await invoke<ArrayBuffer>('get_book_page', { path, page })]),
  };
}
