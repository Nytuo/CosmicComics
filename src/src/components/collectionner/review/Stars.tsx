import { Star } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { cn } from '@/lib/utils.ts';

/** Five stars. Choosing the current one again takes the rating away. */
export default function Stars({
  value,
  onChange,
  size = 'size-6',
  className,
}: {
  value: number | null;
  onChange: (value: number | null) => void;
  size?: string;
  className?: string;
}) {
  const { t } = useTranslation();
  return (
    <div
      className={cn('flex items-center', className)}
      role="radiogroup"
      aria-label={t('rating')}
    >
      {[1, 2, 3, 4, 5].map((star) => (
        <button
          key={star}
          type="button"
          role="radio"
          aria-checked={value === star}
          aria-label={`${star}/5`}
          onClick={() => onChange(star === value ? null : star)}
          className="flex size-10 items-center justify-center rounded-full transition-colors hover:bg-accent active:bg-accent"
        >
          <Star
            className={cn(
              size,
              'transition-colors',
              value !== null && star <= value
                ? 'fill-yellow-400 text-yellow-400'
                : 'text-muted-foreground/60'
            )}
          />
        </button>
      ))}
    </div>
  );
}
