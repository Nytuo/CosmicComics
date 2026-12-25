import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Eye, MessageSquareText, Pencil } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import {
  Card,
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card.tsx';
import * as ReviewsAPI from '@/API/ReviewsAPI';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { ANSWERS, questionsFor } from '@/lib/review/questions.ts';
import { isBookItem } from '../home/libraryIndex.ts';
import ReviewDialog from './ReviewDialog.tsx';

/** The reader's review of the item on screen, or an invitation to write it. */
export default function ReviewCard({
  item,
  rating,
  onRated,
}: {
  item: DisplayBook | DisplaySeries;
  rating: number | null;
  onRated: (rating: number | null) => void;
}) {
  const { t, i18n } = useTranslation();
  const [review, setReview] = React.useState<
    ReviewsAPI.Review | null | undefined
  >();
  const [editing, setEditing] = React.useState(false);
  const [revealed, setRevealed] = React.useState(false);

  React.useEffect(() => {
    let alive = true;
    setReview(undefined);
    setRevealed(false);
    ReviewsAPI.getReview(item.id).then(
      (found) => alive && setReview(found),
      () => {}
    );
    return () => {
      alive = false;
    };
  }, [item.id]);

  // Unknown while loading, and when a server cannot be reached: writing then
  // could replace a review that exists.
  if (review === undefined || !/^(book|series):/.test(item.id)) return null;

  const hidden = review?.spoiler && !revealed;
  const answered = review?.kind
    ? questionsFor(review.kind, !isBookItem(item)).filter(
        ({ id }) => review.answers[id] !== undefined
      )
    : [];

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <MessageSquareText className="h-4 w-4" />
          {t('review_title')}
          {review?.score != null && (
            <span className="text-sm font-normal text-muted-foreground tabular-nums">
              {t('review_score', { score: Math.round(review.score) })}
            </span>
          )}
        </CardTitle>
        <CardAction>
          <Button
            variant="outline"
            size="sm"
            className="gap-1.5"
            onClick={() => setEditing(true)}
          >
            <Pencil className="size-3.5" />
            {t(review ? 'EDIT' : 'review_write')}
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="space-y-4">
        {!review && (
          <p className="text-sm text-muted-foreground">{t('review_none')}</p>
        )}
        {review?.text &&
          (hidden ? (
            <Button
              variant="secondary"
              size="sm"
              className="gap-1.5"
              onClick={() => setRevealed(true)}
            >
              <Eye className="size-3.5" />
              {t('review_reveal')}
            </Button>
          ) : (
            <p className="text-sm leading-relaxed whitespace-pre-line">
              {review.text}
            </p>
          ))}
        {answered.length > 0 && !hidden && (
          <dl className="grid gap-x-8 gap-y-3 sm:grid-cols-2">
            {answered.map(({ id }) => (
              <div key={id} className="space-y-1">
                <div className="flex justify-between gap-3 text-xs">
                  <dt className="font-medium">{t(`review_${id}`)}</dt>
                  <dd className="text-right text-muted-foreground">
                    {t(`review_${id}_${review!.answers[id]}`)}
                  </dd>
                </div>
                <div className="h-1.5 overflow-hidden rounded-full bg-muted">
                  <div
                    className="h-full rounded-full bg-secondary"
                    style={{
                      width: `${((ANSWERS - 1 - review!.answers[id]) / (ANSWERS - 1)) * 100}%`,
                    }}
                  />
                </div>
              </div>
            ))}
          </dl>
        )}
        {review?.updated_at && (
          <p className="text-xs text-muted-foreground">
            {new Date(review.updated_at).toLocaleDateString(i18n.language)}
          </p>
        )}
      </CardContent>
      {editing && (
        <ReviewDialog
          item={item}
          rating={rating}
          review={review}
          onClose={() => setEditing(false)}
          onSaved={(saved, stars) => {
            setReview(saved);
            onRated(stars);
          }}
        />
      )}
    </Card>
  );
}
