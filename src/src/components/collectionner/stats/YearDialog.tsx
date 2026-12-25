import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronLeft, ChevronRight, Lock } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import * as StatsAPI from '@/API/StatsAPI';
import { cn } from '@/lib/utils.ts';
import { formatDuration, weekdayNames } from './format.ts';

const peak = (values: number[]) => values.indexOf(Math.max(...values));

function Panel({
  className,
  label,
  children,
}: {
  className?: string;
  label: string;
  children: React.ReactNode;
}) {
  return (
    <section
      className={cn(
        'relative flex flex-col justify-end overflow-hidden rounded-sm border-2 border-foreground p-4',
        className
      )}
    >
      <h3 className="mb-auto pb-3 text-xs font-semibold tracking-wide uppercase opacity-75">
        {label}
      </h3>
      {children}
    </section>
  );
}

const Big = ({ children }: { children: React.ReactNode }) => (
  <p className="text-4xl leading-none font-black tabular-nums sm:text-5xl">
    {children}
  </p>
);

/** A year of reading, told as a page of panels. */
export default function YearDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.language;
  // January looks back at the year that just ended.
  const [year, setYear] = React.useState(() => {
    const now = new Date();
    return now.getMonth() === 0 ? now.getFullYear() - 1 : now.getFullYear();
  });
  const [data, setData] = React.useState<StatsAPI.YearInComics | null>(null);
  const [error, setError] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (!open) return;
    let alive = true;
    StatsAPI.getYear(year)
      .then((found) => {
        if (!alive) return;
        setError(null);
        setData(found);
      })
      .catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, [open, year]);

  const day = (date: string) =>
    new Date(`${date}T12:00:00`).toLocaleDateString(locale, {
      day: 'numeric',
      month: 'long',
    });
  const years = data?.years ?? [];
  const older = years.find((y) => y < year);
  const newer = [...years].reverse().find((y) => y > year);
  const best = Math.max(1, ...(data?.months ?? []));
  const monthName = (month: number, style: 'long' | 'narrow') =>
    new Date(2024, month, 1).toLocaleDateString(locale, { month: style });

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[92dvh] overflow-y-auto sm:max-w-3xl">
        <div className="flex items-center gap-2 pr-8">
          <Button
            variant="ghost"
            size="icon"
            aria-label={t('year_previous')}
            disabled={older === undefined}
            onClick={() => older !== undefined && setYear(older)}
          >
            <ChevronLeft className="size-5" />
          </Button>
          <DialogTitle className="flex-1 text-center text-xl">
            {t('year_title', { year })}
          </DialogTitle>
          <Button
            variant="ghost"
            size="icon"
            aria-label={t('year_next')}
            disabled={newer === undefined}
            onClick={() => newer !== undefined && setYear(newer)}
          >
            <ChevronRight className="size-5" />
          </Button>
        </div>
        <DialogDescription className="flex items-center justify-center gap-1.5 text-xs">
          <Lock className="size-3" />
          {t('year_private')}
        </DialogDescription>

        {error ? (
          <p className="text-sm text-destructive">{error}</p>
        ) : !data ? (
          <div className="flex justify-center p-10">
            <Spinner className="size-8" />
          </div>
        ) : data.secs === 0 && data.finished === 0 ? (
          <p className="py-16 text-center text-muted-foreground">
            {t('year_empty')}
          </p>
        ) : (
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-6">
            <Panel
              label={t('year_finished')}
              className="col-span-2 min-h-40 bg-secondary text-secondary-foreground sm:col-span-4"
            >
              <p className="text-7xl leading-none font-black tabular-nums sm:text-8xl">
                {data.finished}
              </p>
              {data.first_finished && data.last_finished && (
                <p className="pt-2 text-sm">
                  {t('year_from_to', {
                    first: data.first_finished.title,
                    last: data.last_finished.title,
                  })}
                </p>
              )}
            </Panel>
            <Panel
              label={t('year_time')}
              className="col-span-1 bg-foreground text-background sm:col-span-2"
            >
              <p className="text-3xl leading-none font-black">
                {formatDuration(data.secs)}
              </p>
              <p className="pt-1 text-sm opacity-75">
                {t('year_pages', { pages: data.pages.toLocaleString(locale) })}
              </p>
            </Panel>
            <Panel label={t('year_streak')} className="sm:col-span-2">
              <Big>{data.longest_streak}</Big>
              <p className="pt-1 text-sm text-muted-foreground">
                {t('year_days', { days: data.active_days })}
              </p>
            </Panel>
            <Panel
              label={t('year_months')}
              className="col-span-2 sm:col-span-4"
            >
              <div className="flex h-24 items-end gap-1">
                {data.months.map((secs, month) => (
                  <div
                    key={month}
                    title={`${monthName(month, 'long')}: ${formatDuration(secs)}`}
                    className="flex h-full flex-1 flex-col justify-end text-center text-[10px] text-muted-foreground"
                  >
                    <div
                      className={cn(
                        'rounded-t-xs',
                        month === peak(data.months)
                          ? 'bg-secondary'
                          : 'bg-foreground/35'
                      )}
                      style={{ height: `${(secs / best) * 80}%` }}
                    />
                    {monthName(month, 'narrow')}
                  </div>
                ))}
              </div>
            </Panel>
            {data.top_series.length > 0 && (
              <Panel
                label={t('year_series')}
                className="col-span-2 sm:col-span-3 sm:row-span-2"
              >
                <ol className="space-y-1.5">
                  {data.top_series.map((s, i) => (
                    <li key={s.key} className="flex items-baseline gap-2">
                      <span className="w-5 shrink-0 font-black tabular-nums">
                        {i + 1}
                      </span>
                      <span
                        className={cn(
                          'min-w-0 flex-1 truncate',
                          i === 0 && 'text-lg font-bold'
                        )}
                      >
                        {s.key}
                      </span>
                      <span className="text-xs text-muted-foreground tabular-nums">
                        {formatDuration(s.secs)}
                      </span>
                    </li>
                  ))}
                </ol>
              </Panel>
            )}
            {data.busiest_day && (
              <Panel label={t('year_best_day')} className="sm:col-span-3">
                <p className="text-xl font-bold">
                  {day(data.busiest_day.date)}
                </p>
                <p className="text-sm text-muted-foreground">
                  {formatDuration(data.busiest_day.secs)}
                </p>
              </Panel>
            )}
            {data.secs > 0 && (
              <Panel label={t('year_habit')} className="sm:col-span-3">
                <p className="text-xl font-bold">
                  {weekdayNames(locale)[peak(data.weekdays)]},{' '}
                  {new Date(2024, 0, 1, peak(data.hours)).toLocaleTimeString(
                    locale,
                    { hour: 'numeric' }
                  )}
                </p>
                <p className="text-sm text-muted-foreground">
                  {t('year_new_series', { count: data.new_series })}
                </p>
              </Panel>
            )}
            {[
              { label: t('year_genres'), words: data.genres.map((g) => g.key) },
              {
                label: t('year_creators'),
                words: data.creators.map((c) => c.key),
              },
              { label: t('year_loved'), words: data.loved },
            ]
              .filter(({ words }) => words.length > 0)
              .map(({ label, words }) => (
                <Panel
                  key={label}
                  label={label}
                  className="col-span-2 sm:col-span-2"
                >
                  <p className="text-sm leading-relaxed">{words.join(', ')}</p>
                </Panel>
              ))}
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
