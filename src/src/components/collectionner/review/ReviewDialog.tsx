import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { WandSparkles, X } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import { Textarea } from '@/components/ui/textarea.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as ReviewsAPI from '@/API/ReviewsAPI';
import * as TauriAPI from '@/API/TauriAPI';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import {
  ANSWERS,
  draftOf,
  kindOf,
  questionsFor,
  REVIEW_KINDS,
  scoreOf,
  starsOf,
  type ReviewKind,
} from '@/lib/review/questions.ts';
import { cn } from '@/lib/utils.ts';
import { isBookItem } from '../home/libraryIndex.ts';
import Stars from './Stars.tsx';

const ANSWER_INDEXES = Array.from({ length: ANSWERS }, (_, i) => i);

/** Stars, a written review, and questions that help to find both. */
export default function ReviewDialog({
  item,
  rating,
  review,
  onClose,
  onSaved,
}: {
  item: DisplayBook | DisplaySeries;
  rating: number | null;
  review: ReviewsAPI.Review | null;
  onClose: () => void;
  onSaved: (review: ReviewsAPI.Review | null, rating: number | null) => void;
}) {
  const { t } = useTranslation();
  const spoilerId = React.useId();
  const isBook = isBookItem(item);
  const [kind, setKind] = React.useState<ReviewKind>(
    () => review?.kind || kindOf(item)
  );
  const [answers, setAnswers] = React.useState<Record<string, number>>(
    review?.answers ?? {}
  );
  const [text, setText] = React.useState(review?.text ?? '');
  const [spoiler, setSpoiler] = React.useState(review?.spoiler ?? false);
  // The stars follow the answers until the reader chooses them.
  const [chosen, setChosen] = React.useState<number | null | undefined>(
    rating || undefined
  );
  const [busy, setBusy] = React.useState(false);

  const questions = questionsFor(kind, !isBook);
  const score = scoreOf(questions, answers);
  const suggested = score === null ? null : starsOf(score);
  const stars = chosen === undefined ? suggested : chosen;
  const answered = questions.filter((q) => answers[q.id] !== undefined).length;
  const draft = draftOf(questions, answers, t);

  const answer = (id: string, value: number) =>
    setAnswers(({ [id]: previous, ...others }) =>
      previous === value ? others : { ...others, [id]: value }
    );

  const save = async () => {
    setBusy(true);
    try {
      const asked = new Set(questions.map((q) => q.id));
      const saved = await ReviewsAPI.saveReview({
        item: item.id,
        text,
        spoiler,
        kind,
        answers: Object.fromEntries(
          Object.entries(answers).filter(([id]) => asked.has(id))
        ),
        score,
      });
      if (stars !== (rating || null)) {
        await TauriAPI.updateRating(
          isBook ? 'book' : 'series',
          item.id,
          stars ?? 0
        );
      }
      const empty = !saved.text && Object.keys(saved.answers).length === 0;
      onSaved(empty ? null : saved, stars);
      ToasterHandler(t('review_saved'), 'success');
      onClose();
    } catch (e) {
      ToasterHandler(String(e), 'error');
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:w-[min(44rem,95vw)] sm:max-w-none">
        <DialogHeader>
          <DialogTitle>{t('review_title')}</DialogTitle>
          <DialogDescription className="line-clamp-1">
            {item.title}
          </DialogDescription>
        </DialogHeader>

        <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
          <Stars value={stars} onChange={setChosen} size="size-7" />
          {score !== null && (
            <span className="text-sm text-muted-foreground tabular-nums">
              {t('review_score', { score })}
            </span>
          )}
          {suggested !== null && stars !== suggested && (
            <Button
              variant="link"
              size="sm"
              className="h-auto p-0"
              onClick={() => setChosen(undefined)}
            >
              {t('review_use_suggested', { count: suggested })}
            </Button>
          )}
        </div>

        <div className="space-y-2">
          <div className="flex items-end justify-between gap-3">
            <Label htmlFor={`${spoilerId}-text`}>{t('review_text')}</Label>
            {draft && !text.trim() && (
              <Button
                variant="outline"
                size="sm"
                className="gap-1.5"
                onClick={() => setText(draft)}
              >
                <WandSparkles className="size-3.5" />
                {t('review_draft')}
              </Button>
            )}
          </div>
          <Textarea
            id={`${spoilerId}-text`}
            rows={5}
            maxLength={20000}
            placeholder={t('review_text_hint')}
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
          <div className="flex items-center gap-3">
            <Switch
              id={spoilerId}
              checked={spoiler}
              onCheckedChange={setSpoiler}
            />
            <Label htmlFor={spoilerId}>{t('review_spoiler')}</Label>
          </div>
        </div>

        <section className="space-y-4 border-t pt-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 className="font-semibold">{t('review_questions')}</h3>
              <p className="text-xs text-muted-foreground">
                {t('review_questions_hint', {
                  answered,
                  total: questions.length,
                })}
              </p>
            </div>
            <div className="flex flex-wrap gap-1 rounded-lg bg-muted p-1">
              {REVIEW_KINDS.map((k) => (
                <button
                  key={k}
                  type="button"
                  aria-pressed={k === kind}
                  onClick={() => setKind(k)}
                  className={cn(
                    'rounded-md px-3 py-1.5 text-xs font-medium',
                    k === kind
                      ? 'bg-background text-foreground shadow-sm'
                      : 'text-muted-foreground'
                  )}
                >
                  {t(`review_kind_${k}`)}
                </button>
              ))}
            </div>
          </div>

          {questions.map(({ id }) => (
            <fieldset key={id} className="space-y-2">
              <legend className="mb-2 flex w-full items-center gap-2 text-sm font-medium">
                {t(`review_${id}`)}
                {answers[id] !== undefined && (
                  <button
                    type="button"
                    title={t('review_skip')}
                    aria-label={`${t('review_skip')}: ${t(`review_${id}`)}`}
                    className="text-muted-foreground hover:text-foreground"
                    onClick={() => answer(id, answers[id])}
                  >
                    <X className="size-3.5" />
                  </button>
                )}
              </legend>
              <div className="flex flex-wrap gap-1.5">
                {ANSWER_INDEXES.map((value) => (
                  <button
                    key={value}
                    type="button"
                    aria-pressed={answers[id] === value}
                    onClick={() => answer(id, value)}
                    className={cn(
                      'rounded-full border px-3 py-1.5 text-left text-xs transition-colors',
                      answers[id] === value
                        ? 'border-secondary bg-secondary text-secondary-foreground'
                        : 'border-border bg-muted/40 hover:bg-muted'
                    )}
                  >
                    {t(`review_${id}_${value}`)}
                  </button>
                ))}
              </div>
            </fieldset>
          ))}
        </section>

        <div className="sticky -bottom-6 -mx-6 -mb-6 flex justify-end gap-2 border-t bg-background px-6 py-4 max-md:bottom-0 max-md:mx-0 max-md:mb-0 max-md:px-0">
          <Button variant="outline" onClick={onClose}>
            {t('cancel')}
          </Button>
          <Button onClick={save} disabled={busy}>
            {t('save')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
