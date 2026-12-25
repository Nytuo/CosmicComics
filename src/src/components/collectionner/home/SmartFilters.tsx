import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Save, Sparkles, X } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as ListsAPI from '@/API/ListsAPI';
import { cn } from '@/lib/utils.ts';
import { refreshArrangement } from './homeLayout.ts';
import {
  activeFilterCount,
  defaultFilterState,
  type SearchFilterState,
} from './SearchFilterBar.tsx';

/** Saved filters, one tap away, and a way to save the current one. */
export default function SmartFilters({
  state,
  onChange,
}: {
  state: SearchFilterState;
  onChange: (next: SearchFilterState) => void;
}) {
  const { t } = useTranslation();
  const [saved, setSaved] = React.useState<ListsAPI.BookList[]>([]);
  const [name, setName] = React.useState<string | null>(null);

  const refresh = React.useCallback(() => {
    ListsAPI.getLists().then(
      (lists) => setSaved(lists.filter((l) => l.filter)),
      () => {}
    );
  }, []);
  React.useEffect(refresh, [refresh]);

  const current = JSON.stringify({ ...defaultFilterState, ...state });
  const conditions = (list: ListsAPI.BookList): SearchFilterState => ({
    ...defaultFilterState,
    ...list.filter,
  });
  const active = saved.find((l) => JSON.stringify(conditions(l)) === current);
  const filtering = activeFilterCount(state) > 0 || state.query !== '';

  if (saved.length === 0 && !filtering) return null;

  const attempt = async (action: () => Promise<unknown>) => {
    try {
      await action();
      refresh();
      refreshArrangement();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  };

  const save = (event: React.FormEvent) => {
    event.preventDefault();
    if (!name?.trim()) return;
    attempt(() => ListsAPI.saveList({ name, filter: { ...state } }));
    setName(null);
  };

  return (
    <div className="mb-4 flex flex-wrap items-center gap-2">
      {saved.map((list) => {
        const isActive = list === active;
        return (
          <span
            key={list.id}
            className={cn(
              'flex items-center rounded-full border text-sm',
              isActive
                ? 'border-secondary bg-secondary text-secondary-foreground'
                : 'border-border bg-muted/50'
            )}
          >
            <button
              type="button"
              aria-pressed={isActive}
              className="flex items-center gap-1.5 py-1.5 pr-3 pl-3"
              onClick={() =>
                onChange(isActive ? defaultFilterState : conditions(list))
              }
            >
              <Sparkles className="size-3.5" />
              {list.name}
            </button>
            {isActive && list.mine && (
              <button
                type="button"
                className="py-1.5 pr-2.5"
                title={t('smart_filter_delete')}
                aria-label={`${t('smart_filter_delete')} ${list.name}`}
                onClick={() => attempt(() => ListsAPI.deleteList(list.id))}
              >
                <X className="size-3.5" />
              </button>
            )}
          </span>
        );
      })}
      {filtering && !active && name === null && (
        <Button
          variant="ghost"
          size="sm"
          className="gap-1.5 text-muted-foreground"
          onClick={() => setName('')}
        >
          <Save className="size-3.5" />
          {t('smart_filter_save')}
        </Button>
      )}
      {name !== null && (
        <form onSubmit={save} className="flex items-center gap-2">
          <Input
            autoFocus
            className="h-8 w-44"
            placeholder={t('list_name')}
            aria-label={t('list_name')}
            maxLength={200}
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === 'Escape' && setName(null)}
          />
          <Button type="submit" size="sm" disabled={!name.trim()}>
            {t('save')}
          </Button>
        </form>
      )}
    </div>
  );
}
