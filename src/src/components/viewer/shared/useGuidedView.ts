import * as React from 'react';
import type { Panel } from '@/API/TauriAPI';

/** A page shown whole, before its first panel. */
const WHOLE = -1;

export interface GuidedView {
  /** The panel to fill the screen with, or `null` for the whole page. */
  focus: Panel | null;
  /** Its place on the page, `null` when the page is shown whole. */
  at: number | null;
  count: number;
  /** Moves by one panel. `false` when the page has to be turned instead. */
  step: (direction: 1 | -1) => boolean;
  /** Goes straight to a panel, for instance the one left on another device. */
  show: (page: number, at: number) => void;
}

/** Leads through the panels of each page, in reading order. */
export function useGuidedView(
  enabled: boolean,
  page: number,
  total: number,
  /** Panels of a page. Has to stay the same between renders. */
  load: (page: number) => Promise<Panel[]>
): GuidedView {
  const [found, setFound] = React.useState<{
    load: typeof load;
    pages: Record<number, Panel[]>;
  }>({ load, pages: {} });
  const [place, setPlace] = React.useState({ page: -1, at: WHOLE });
  const asked = React.useRef<{ load: typeof load; pages: Set<number> }>({
    load,
    pages: new Set(),
  });

  React.useEffect(() => {
    if (!enabled) return;
    if (asked.current.load !== load) {
      asked.current = { load, pages: new Set() };
    }
    const { pages } = asked.current;
    for (const p of [page, page + 1, page - 1]) {
      if (p < 0 || p >= total || pages.has(p)) continue;
      pages.add(p);
      // A page whose panels cannot be told is read whole.
      load(p)
        .catch((): Panel[] => [])
        .then((panels) =>
          setFound((all) => ({
            load,
            pages: { ...(all.load === load ? all.pages : {}), [p]: panels },
          }))
        );
    }
  }, [enabled, load, page, total]);

  const panels =
    (enabled && found.load === load ? found.pages[page] : undefined) ?? [];
  const count = panels.length;
  // Coming back from the next page, `at` is past the end: the last panel.
  const at =
    place.page === page && count > 0 ? Math.min(place.at, count - 1) : WHOLE;

  const step = React.useCallback(
    (direction: 1 | -1) => {
      const next = at + direction;
      if (count > 0 && next >= WHOLE && next < count) {
        setPlace({ page, at: next });
        return true;
      }
      setPlace(
        direction === -1
          ? { page: page - 1, at: Infinity }
          : { page: page + 1, at: WHOLE }
      );
      return false;
    },
    [at, count, page]
  );
  const show = React.useCallback(
    (p: number, panel: number) => setPlace({ page: p, at: panel }),
    []
  );

  return {
    focus: at === WHOLE ? null : panels[at],
    at: at === WHOLE ? null : at,
    count,
    step,
    show,
  };
}
