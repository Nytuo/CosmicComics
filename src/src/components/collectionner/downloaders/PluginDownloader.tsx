import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowLeft, BookOpen, Download, Search } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Progress } from '@/components/ui/progress.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import * as PluginAPI from '@/API/PluginAPI';

type Shown<T> =
  | { state: 'loading' }
  | { state: 'failed'; error: string }
  | { state: 'ready'; value: T };

type Job =
  | { state: 'running'; done: number; total: number }
  | { state: 'done'; path: string }
  | { state: 'failed'; error: string };

const said = (e: unknown) => (e instanceof Error ? e.message : String(e));

const label = (chapter: PluginAPI.PluginChapter) =>
  [
    chapter.volume && `Vol.${chapter.volume}`,
    chapter.number && `Ch.${chapter.number}`,
    chapter.title,
  ]
    .filter(Boolean)
    .join(' ') || chapter.id;

/** The screens of a plugin: what is new, a search, a series and its chapters. */
export default function PluginDownloader({
  plugin,
}: {
  plugin: PluginAPI.InstalledPlugin;
}) {
  const { t, i18n } = useTranslation();
  const [query, setQuery] = React.useState('');
  const [items, setItems] = React.useState<Shown<PluginAPI.PluginItem[]>>({
    state: 'loading',
  });
  const [series, setSeries] =
    React.useState<Shown<PluginAPI.PluginDetails> | null>(null);
  const [jobs, setJobs] = React.useState<Record<string, Job>>({});
  // Only the last thing asked for is shown.
  const asked = React.useRef(0);

  const browse = React.useCallback(
    async (text: string) => {
      const mine = ++asked.current;
      setItems({ state: 'loading' });
      const next = await PluginAPI.browsePlugin(plugin.id, text)
        .then((value) => ({ state: 'ready' as const, value }))
        .catch((e) => ({ state: 'failed' as const, error: said(e) }));
      if (mine === asked.current) setItems(next);
    },
    [plugin.id]
  );
  React.useEffect(() => {
    void browse('');
  }, [browse]);

  React.useEffect(() => {
    const listening = PluginAPI.onPluginProgress((p) => {
      if (p.plugin !== plugin.id) return;
      setJobs((all) => ({
        ...all,
        [p.chapter]: { state: 'running', done: p.done, total: p.total },
      }));
    });
    return () => void listening.then((stop) => stop());
  }, [plugin.id]);

  const open = async (id: string) => {
    const mine = ++asked.current;
    setSeries({ state: 'loading' });
    const next = await PluginAPI.pluginDetails(plugin.id, id)
      .then((value) => ({ state: 'ready' as const, value }))
      .catch((e) => ({ state: 'failed' as const, error: said(e) }));
    if (mine === asked.current) setSeries(next);
  };

  const download = async (
    of: PluginAPI.PluginDetails,
    chapter: PluginAPI.PluginChapter
  ) => {
    const set = (job: Job) => setJobs((all) => ({ ...all, [chapter.id]: job }));
    set({ state: 'running', done: 0, total: 0 });
    try {
      const path = await PluginAPI.downloadFromPlugin(plugin.id, of, chapter);
      set({ state: 'done', path });
    } catch (e) {
      set({ state: 'failed', error: said(e) });
    }
  };

  const read = (path: string) => {
    localStorage.setItem('currentBook', path);
    window.location.assign('/viewer');
  };

  if (series) {
    return (
      <div className="space-y-4 py-4">
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            asked.current++;
            setSeries(null);
          }}
        >
          <ArrowLeft className="size-4" />
          {t('back')}
        </Button>
        {series.state === 'loading' && <Spinner className="mx-auto size-6" />}
        {series.state === 'failed' && (
          <p className="text-sm text-destructive">{series.error}</p>
        )}
        {series.state === 'ready' && (
          <>
            <div className="flex gap-4">
              {series.value.cover && (
                <img
                  src={series.value.cover}
                  alt=""
                  referrerPolicy="no-referrer"
                  className="h-48 w-32 shrink-0 rounded-md object-cover"
                />
              )}
              <div className="min-w-0 space-y-2">
                <h2 className="text-xl font-bold">{series.value.title}</h2>
                <p className="text-sm text-muted-foreground">
                  {[
                    ...new Set([
                      ...series.value.writers,
                      ...series.value.artists,
                    ]),
                    series.value.year,
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </p>
                <p className="line-clamp-5 text-sm">
                  {series.value.description}
                </p>
              </div>
            </div>
            {series.value.chapters.length === 0 ? (
              <p className="py-6 text-center text-muted-foreground">
                {t('plugin_no_chapters')}
              </p>
            ) : (
              <ul className="divide-y rounded-lg border">
                {series.value.chapters.map((chapter) => {
                  const job = jobs[chapter.id];
                  return (
                    <li
                      key={chapter.id}
                      className="flex items-center gap-3 p-3"
                    >
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-sm">{label(chapter)}</p>
                        <p className="truncate text-xs text-muted-foreground">
                          {[
                            chapter.language,
                            chapter.group,
                            chapter.date &&
                              new Date(chapter.date).toLocaleDateString(
                                i18n.language
                              ),
                          ]
                            .filter(Boolean)
                            .join(' · ')}
                        </p>
                        {job?.state === 'running' && (
                          <Progress
                            className="mt-2"
                            value={job.total ? (job.done * 100) / job.total : 0}
                          />
                        )}
                        {job?.state === 'failed' && (
                          <p className="text-xs text-destructive">
                            {job.error}
                          </p>
                        )}
                      </div>
                      {job?.state === 'done' ? (
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() => read(job.path)}
                        >
                          <BookOpen className="size-4" />
                          {t('opds_read')}
                        </Button>
                      ) : (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={job?.state === 'running'}
                          onClick={() => download(series.value, chapter)}
                        >
                          {job?.state === 'running' ? (
                            <Spinner className="size-4" />
                          ) : (
                            <Download className="size-4" />
                          )}
                          {t('download')}
                        </Button>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </>
        )}
      </div>
    );
  }

  return (
    <div className="space-y-4 py-4">
      <form
        className="flex max-w-xl gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void browse(query);
        }}
      >
        <Input
          type="search"
          aria-label={t('search')}
          placeholder={t('plugin_search_in', { name: plugin.name })}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <Button type="submit">
          <Search className="size-4" />
          {t('search')}
        </Button>
      </form>
      {items.state === 'loading' && <Spinner className="mx-auto size-6" />}
      {items.state === 'failed' && (
        <p className="text-sm text-destructive">{items.error}</p>
      )}
      {items.state === 'ready' &&
        (items.value.length === 0 ? (
          <p className="py-10 text-center text-muted-foreground">
            {t('plugin_nothing')}
          </p>
        ) : (
          <ul className="grid grid-cols-2 gap-3 sm:grid-cols-4 lg:grid-cols-6">
            {items.value.map((item) => (
              <li key={item.id}>
                <button
                  type="button"
                  onClick={() => open(item.id)}
                  className="w-full space-y-1 rounded-lg p-1.5 text-left hover:bg-muted/60"
                >
                  {item.cover ? (
                    <img
                      src={item.cover}
                      alt=""
                      loading="lazy"
                      referrerPolicy="no-referrer"
                      className="aspect-2/3 w-full rounded-md bg-muted object-cover"
                    />
                  ) : (
                    <div className="aspect-2/3 w-full rounded-md bg-muted" />
                  )}
                  <span className="line-clamp-2 text-sm font-medium">
                    {item.title}
                  </span>
                  {item.subtitle && (
                    <span className="block truncate text-xs text-muted-foreground">
                      {item.subtitle}
                    </span>
                  )}
                </button>
              </li>
            ))}
          </ul>
        ))}
    </div>
  );
}
