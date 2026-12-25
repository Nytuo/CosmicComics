import * as React from 'react';
import { Check } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { cn } from '@/lib/utils.ts';
import { selectable, type Item, type Selection } from './selection.ts';

/** Lays a checkbox over a card: while picking, a click no longer opens it. */
export default function SelectableCard({
  item,
  among,
  selection,
  className,
  children,
}: {
  item: Item;
  among: Item[];
  selection: Selection;
  className?: string;
  children: React.ReactNode;
}) {
  const { t } = useTranslation();
  const chosen = selection.chosen.has(item.id);
  const possible = selectable(item);
  return (
    <div className={cn('relative', !possible && 'opacity-40', className)}>
      <div inert>{children}</div>
      <button
        type="button"
        role="checkbox"
        aria-checked={chosen}
        aria-label={`${t('bulk_select')}: ${item.title}`}
        disabled={!possible}
        onClick={(e) => selection.toggle(item, among, e.shiftKey)}
        className={cn(
          'absolute inset-0 z-20 rounded-2xl ring-inset transition-shadow',
          chosen ? 'bg-secondary/20 ring-4 ring-secondary' : 'hover:bg-white/5'
        )}
      >
        <span
          className={cn(
            'absolute top-2 right-2 flex size-7 items-center justify-center rounded-full border-2 border-white shadow',
            chosen ? 'bg-secondary text-secondary-foreground' : 'bg-black/50'
          )}
        >
          {chosen && <Check className="size-4" />}
        </span>
      </button>
    </div>
  );
}
