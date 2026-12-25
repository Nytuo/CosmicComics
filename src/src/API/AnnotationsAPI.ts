import { invoke } from '@/lib/backend';

export interface Annotation {
  id: string;
  /** A book of a library, or whatever names a file outside of one. */
  book_id: string;
  /** Place in the book, as an EPUB CFI. */
  place: string;
  quote: string;
  text: string;
  color: string;
  chapter: string;
  created_at: string;
}

export const getAnnotations = (bookId: string): Promise<Annotation[]> =>
  invoke('get_annotations', { bookId });

/** Adds an annotation, or replaces the one with its id. */
export const saveAnnotation = (annotation: Annotation): Promise<Annotation> =>
  invoke('save_annotation', { annotation });

export const deleteAnnotation = (annotationId: string): Promise<void> =>
  invoke('delete_annotation', { annotationId });

/** An id made here, so that annotations can be written without a network. */
export function newAnnotationId(bookId: string): string {
  const bytes = crypto.getRandomValues(new Uint8Array(12));
  const name = Array.from(bytes, (b) => b.toString(16).padStart(2, '0'));
  const server = /^book:[^@]+(@\w+)$/.exec(bookId)?.[1] ?? '';
  return `annotation:${name.join('')}${server}`;
}
