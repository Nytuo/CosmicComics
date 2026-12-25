import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { providerEnum } from '@/utils/utils.ts';

/** The words are translations: `review_<id>`, then `review_<id>_0` to `_5`. */
export interface Question {
  id: string;
  /** How much it counts next to the others. */
  weight: number;
}

export const REVIEW_KINDS = ['comic', 'manga', 'novel', 'nonfiction'] as const;
export type ReviewKind = (typeof REVIEW_KINDS)[number];

/** Each question offers this many answers, from the best to the worst. */
export const ANSWERS = 6;
const WORST = ANSWERS - 1;

const q = (id: string, weight: number): Question => ({ id, weight });

const QUESTIONS: Record<ReviewKind, Question[]> = {
  comic: [
    q('art', 1.5),
    q('layout', 1.2),
    q('colors', 0.9),
    q('story', 1.5),
    q('characters', 1.3),
    q('dialogue', 0.9),
    q('pacing', 1.1),
    q('world', 0.8),
    q('emotion', 1.1),
    q('ending', 1),
  ],
  manga: [
    q('art', 1.5),
    q('layout', 1.2),
    q('story', 1.5),
    q('characters', 1.3),
    q('hooks', 1),
    q('pacing', 1.1),
    q('world', 0.9),
    q('originality', 0.9),
    q('emotion', 1.1),
    q('ending', 1),
  ],
  novel: [
    q('prose', 1.5),
    q('story', 1.5),
    q('characters', 1.4),
    q('dialogue', 0.9),
    q('pacing', 1.1),
    q('world', 1),
    q('themes', 1),
    q('emotion', 1.2),
    q('ending', 1.1),
  ],
  nonfiction: [
    q('ideas', 1.5),
    q('clarity', 1.3),
    q('sources', 1.1),
    q('useful', 1.2),
    q('prose', 1),
    q('pacing', 0.8),
  ],
};

export function questionsFor(kind: ReviewKind, isSeries: boolean): Question[] {
  return [
    ...QUESTIONS[kind],
    ...(isSeries ? [q('length', 1)] : []),
    q('reread', 0.8),
    q('overall', 2),
  ];
}

const MANGA =
  /\b(manga|manhwa|manhua|webtoon|shou?nen|shou?jo|seinen|josei)\b/i;
const NONFICTION =
  /\b(non-?fiction|biograph|history|science(?! fiction)|essay|business|self-help|cooking|travel|philosophy)/i;

/** A guess the reader can change. */
export function kindOf(item: DisplayBook | DisplaySeries): ReviewKind {
  const provider = Number(item.provider_id);
  const isBook = 'page_count' in item;
  const extra = item.extra ?? {};
  const genres = [
    ...('genres' in item ? (item.genres ?? []) : []),
    extra.genres,
    extra.categories,
    extra.subjects,
  ].join(' ');
  const format = isBook ? item.format : '';
  if (
    provider === providerEnum.Anilist ||
    provider === providerEnum.MangaDex ||
    provider === providerEnum.Viz ||
    MANGA.test(`${genres} ${format}`)
  ) {
    return 'manga';
  }
  const isText =
    provider === providerEnum.GBooks ||
    provider === providerEnum.OL ||
    /epub|mobi|azw/i.test(format) ||
    (isBook && /\.epub$/i.test(item.path ?? ''));
  if (!isText || /\b(comic|graphic novel)/i.test(genres)) return 'comic';
  return NONFICTION.test(genres) ? 'nonfiction' : 'novel';
}

/** Skipped questions count for nothing, neither for nor against the book. */
export function scoreOf(
  questions: Question[],
  answers: Record<string, number>
): number | null {
  let got = 0;
  let most = 0;
  for (const { id, weight } of questions) {
    const answer = answers[id];
    if (answer === undefined) continue;
    got += ((WORST - answer) / WORST) * weight;
    most += weight;
  }
  return most > 0 ? Math.round((got / most) * 100) : null;
}

/** 0 stars mean "not rated", so the worst book still gets one. */
export const starsOf = (score: number): number =>
  Math.min(5, Math.max(1, Math.round(score / 20)));

/** A first text to start from: what stood out, for better or worse. */
export function draftOf(
  questions: Question[],
  answers: Record<string, number>,
  t: (key: string) => string
): string {
  const answered = questions.filter(
    ({ id }) => id !== 'overall' && answers[id] !== undefined
  );
  const describe = ({ id }: Question) =>
    `${t(`review_${id}`)}: ${t(`review_${id}_${answers[id]}`)}.`;
  const part = (title: string, keep: (answer: number) => boolean) => {
    const lines = answered.filter(({ id }) => keep(answers[id])).map(describe);
    return lines.length > 0 ? [`${t(title)}\n${lines.join('\n')}`] : [];
  };
  const verdict =
    answers.overall === undefined
      ? []
      : [`${t(`review_overall_${answers.overall}`)}.`];
  return [
    ...verdict,
    ...part('review_liked', (a) => a <= 1),
    ...part('review_disliked', (a) => a >= 3),
  ].join('\n\n');
}
