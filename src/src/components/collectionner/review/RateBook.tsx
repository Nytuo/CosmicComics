import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { MessageSquareText } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as ReviewsAPI from '@/API/ReviewsAPI';
import * as TauriAPI from '@/API/TauriAPI';
import type { DisplayBook } from '@/interfaces/IDisplayBook.ts';
import ReviewDialog from './ReviewDialog.tsx';
import Stars from './Stars.tsx';

/** Stars and a review, offered while the book is fresh in mind. */
export default function RateBook({ book }: { book: DisplayBook }) {
  const { t } = useTranslation();
  const [rating, setRating] = React.useState<number | null>(book.note || null);
  const [review, setReview] = React.useState<ReviewsAPI.Review | null>(null);
  const [editing, setEditing] = React.useState(false);

  const rate = (stars: number | null) => {
    setRating(stars);
    TauriAPI.updateRating('book', book.id, stars ?? 0).catch((e) =>
      ToasterHandler(String(e), 'error')
    );
  };

  const write = async () => {
    try {
      setReview(await ReviewsAPI.getReview(book.id));
      setEditing(true);
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  };

  return (
    <div className="flex flex-col items-center gap-1">
      <Stars value={rating} onChange={rate} size="size-7" className="gap-1" />
      <Button
        variant="ghost"
        size="sm"
        className="gap-1.5 text-muted-foreground"
        onClick={write}
      >
        <MessageSquareText className="size-4" />
        {t('review_write')}
      </Button>
      {editing && (
        <ReviewDialog
          item={book}
          rating={rating}
          review={review}
          onClose={() => setEditing(false)}
          onSaved={(_, stars) => setRating(stars)}
        />
      )}
    </div>
  );
}
