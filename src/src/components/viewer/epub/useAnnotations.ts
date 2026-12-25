import * as React from 'react';
import type { Rendition } from 'epubjs';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as AnnotationsAPI from '@/API/AnnotationsAPI';
import type { Annotation } from '@/API/AnnotationsAPI';

export const COLORS: Record<string, string> = {
  yellow: '#facc15',
  green: '#4ade80',
  blue: '#60a5fa',
  pink: '#f472b6',
};
export const DEFAULT_COLOR = 'yellow';

type Marked = Pick<Annotation, 'place' | 'quote' | 'chapter'>;

/** The highlights and notes of a book, kept and drawn on its pages. */
export function useAnnotations(
  bookId: string | null,
  view: Rendition | null,
  onOpen: (id: string) => void
) {
  const [annotations, setAnnotations] = React.useState<Annotation[]>([]);
  const drawn = React.useRef(new Map<string, Annotation>());
  const open = React.useRef(onOpen);
  React.useLayoutEffect(() => {
    open.current = onOpen;
  });

  React.useEffect(() => {
    setAnnotations([]);
    if (!bookId) return;
    let alive = true;
    AnnotationsAPI.getAnnotations(bookId).then(
      (found) => alive && setAnnotations(found),
      (e) => console.warn('Annotations could not be read:', e)
    );
    return () => {
      alive = false;
    };
  }, [bookId]);

  React.useEffect(() => {
    drawn.current.clear();
  }, [view]);

  React.useEffect(() => {
    if (!view) return;
    const wanted = new Map(annotations.map((a) => [a.id, a]));
    for (const [id, old] of drawn.current) {
      const now = wanted.get(id);
      if (now?.color === old.color && now.place === old.place) continue;
      view.annotations.remove(old.place, 'highlight');
      drawn.current.delete(id);
    }
    for (const [id, annotation] of wanted) {
      if (drawn.current.has(id)) continue;
      const fill = COLORS[annotation.color] ?? COLORS[DEFAULT_COLOR];
      try {
        view.annotations.highlight(
          annotation.place,
          {},
          () => open.current(id),
          'epub-note',
          { fill, 'fill-opacity': '0.35' }
        );
        drawn.current.set(id, annotation);
      } catch (e) {
        console.warn('A highlight could not be drawn:', e);
      }
    }
  }, [annotations, view]);

  const save = React.useCallback(async (annotation: Annotation) => {
    const put = (next: Annotation) =>
      setAnnotations((all) => [...all.filter((a) => a.id !== next.id), next]);
    put(annotation);
    try {
      put(await AnnotationsAPI.saveAnnotation(annotation));
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  }, []);

  const add = React.useCallback(
    (marked: Marked, color: string): Annotation | null => {
      if (!bookId) return null;
      const annotation: Annotation = {
        ...marked,
        id: AnnotationsAPI.newAnnotationId(bookId),
        book_id: bookId,
        text: '',
        color,
        created_at: new Date().toISOString(),
      };
      save(annotation);
      return annotation;
    },
    [bookId, save]
  );

  const remove = React.useCallback(async (id: string) => {
    setAnnotations((all) => all.filter((a) => a.id !== id));
    await AnnotationsAPI.deleteAnnotation(id).catch((e) =>
      ToasterHandler(String(e), 'error')
    );
  }, []);

  return { annotations, add, save, remove };
}
