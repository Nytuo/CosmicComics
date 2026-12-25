import * as TauriAPI from '@/API/TauriAPI';
import type { DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { serverOf } from '@/lib/backend';
import { providerEnum } from '@/utils/utils.ts';

/** What the other series is to this one, and what this one is to it. */
const INVERSE = {
  sequel: 'prequel',
  prequel: 'sequel',
  spin_off: 'parent',
  parent: 'spin_off',
  adaptation: 'source',
  source: 'adaptation',
  alternative: 'alternative',
  shared_world: 'shared_world',
  other: 'other',
} as const;

export type LinkKind = keyof typeof INVERSE;
export const LINK_KINDS = Object.keys(INVERSE) as LinkKind[];

interface StoredLink {
  /** `series:…`. Called so for servers to recognise it as theirs. */
  item: string;
  kind: LinkKind;
}

export interface SeriesLink {
  series: DisplaySeries;
  kind: LinkKind;
  /** Known from the metadata: there is nothing to remove. */
  automatic: boolean;
}

/** AniList's words for the same things. */
const FROM_ANILIST: Record<string, LinkKind> = {
  SEQUEL: 'sequel',
  PREQUEL: 'prequel',
  SIDE_STORY: 'spin_off',
  SPIN_OFF: 'spin_off',
  PARENT: 'parent',
  ADAPTATION: 'adaptation',
  SOURCE: 'source',
  ALTERNATIVE: 'alternative',
  CHARACTER: 'shared_world',
};

const storedLinks = (series: DisplaySeries): StoredLink[] => {
  const links = series.extra?.links;
  return Array.isArray(links)
    ? links.filter((l) => typeof l?.item === 'string' && l.kind in INVERSE)
    : [];
};

const digits = (text: unknown) => String(text ?? '').replace(/\D/g, '');

/** The series of the library linked to this one, by hand or by AniList. */
export function linksOf(
  series: DisplaySeries,
  library: DisplaySeries[]
): SeriesLink[] {
  const byId = new Map(library.map((s) => [s.id, s]));
  const links = new Map<string, SeriesLink>();
  for (const { item, kind } of storedLinks(series)) {
    const found = byId.get(item);
    if (found) links.set(item, { series: found, kind, automatic: false });
  }
  const relations = series.extra?.relations;
  if (
    Number(series.provider_id) === providerEnum.Anilist &&
    Array.isArray(relations)
  ) {
    const byAnilist = new Map(
      library
        .filter(
          (s) =>
            Number(s.provider_id) === providerEnum.Anilist &&
            serverOf(s.id) === serverOf(series.id)
        )
        .map((s) => [digits(s.external_id), s])
    );
    for (const relation of relations) {
      const found = byAnilist.get(digits(relation?.id));
      if (!found || found.id === series.id || links.has(found.id)) continue;
      const word = relation.relationType ?? relation.relation_type;
      const kind = FROM_ANILIST[String(word).toUpperCase()] ?? 'other';
      links.set(found.id, { series: found, kind, automatic: true });
    }
  }
  return [...links.values()].sort(
    (a, b) => LINK_KINDS.indexOf(a.kind) - LINK_KINDS.indexOf(b.kind)
  );
}

async function change(id: string, other: string, kind: LinkKind | null) {
  // Read again: the copy on screen may be older than another change.
  const series = await TauriAPI.getSeriesById(id);
  const links = storedLinks(series).filter((l) => l.item !== other);
  if (kind) links.push({ item: other, kind });
  await TauriAPI.updateFields('series', id, { 'extra.links': links });
}

/** `other` is the `kind` of `series`: both remember it, each its own way. */
export async function linkSeries(
  series: string,
  other: string,
  kind: LinkKind
) {
  await change(series, other, kind);
  await change(other, series, INVERSE[kind]);
}

export async function unlinkSeries(series: string, other: string) {
  await change(series, other, null);
  await change(other, series, null);
}
