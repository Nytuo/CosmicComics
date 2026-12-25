import { invoke } from '@/lib/backend';
import type { ReviewKind } from '@/lib/review/questions';

/** What the reader thinks of an item, beyond its stars. */
export interface Review {
  /** `book:…` or `series:…`. */
  item: string;
  text: string;
  spoiler: boolean;
  kind: ReviewKind | '';
  /** Question → chosen answer, 0 being the best. */
  answers: Record<string, number>;
  /** From 0 to 100, or nothing without answers. */
  score: number | null;
  updated_at: string;
}

export const getReview = async (item: string): Promise<Review | null> =>
  (await invoke<Review[]>('get_reviews', { item }))?.[0] ?? null;

/** A review that says nothing is removed. */
export const saveReview = (
  review: Omit<Review, 'updated_at'>
): Promise<Review> => invoke('save_review', { review });
