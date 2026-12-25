import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Puzzle } from 'lucide-react';
import {
  Tabs,
  TabsList,
  TabsTrigger,
  TabsContent,
} from '@/components/ui/tabs.tsx';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Progress } from '@/components/ui/progress.tsx';
import * as TauriAPI from '@/API/TauriAPI.ts';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import Logger from '@/logger.ts';
import MarvelUnlimitedDownloader from './MarvelUnlimitedDownloader.tsx';
import PluginDownloader from './PluginDownloader.tsx';
import PluginManager from './PluginManager.tsx';
import { BUILT_IN, hiddenBuiltIns, saveHiddenBuiltIns } from './builtIn.ts';
import * as PluginAPI from '@/API/PluginAPI';
import GetComicsDownloader from './GetComicsDownloader.tsx';
import DCInfiniteDownloader from './DCInfiniteDownloader.tsx';
import VizDownloader from './VizDownloader.tsx';

function UrlDownloaderTab() {
  const { t } = useTranslation();
  const [downloadStarted, setDownloadStarted] = React.useState(false);
  const [downloadPath, setDownloadPath] = React.useState<string | null>(null);
  const [progress, setProgress] = React.useState(0);
  const [progressMessage, setProgressMessage] = React.useState('');
  const nameRef = React.useRef<HTMLInputElement>(null);
  const volRef = React.useRef<HTMLInputElement>(null);
  const urlRef = React.useRef<HTMLInputElement>(null);
  const progressIntervalRef = React.useRef<number | null>(null);

  React.useEffect(() => {
    return () => {
      if (progressIntervalRef.current)
        clearInterval(progressIntervalRef.current);
    };
  }, []);

  async function downloader(): Promise<void> {
    const url = urlRef.current?.value ?? '';
    const name = nameRef.current?.value ?? '';
    const vol = volRef.current?.value ?? '1';

    if (!url || !name) {
      ToasterHandler(t('please-fill-in-all-required-fields'), 'error');
      return;
    }

    setDownloadStarted(true);
    setDownloadPath(null);
    setProgress(0);
    setProgressMessage(t('starting-download'));

    progressIntervalRef.current = window.setInterval(async () => {
      try {
        const progressData = await TauriAPI.getProgress('download');
        if (progressData) {
          setProgress(parseInt(progressData.percentage) || 0);
          setProgressMessage(progressData.current_file || '');
        }
      } catch (err) {
        Logger.error(`Error getting progress: ${err}`);
      }
    }, 500);

    try {
      const path = await TauriAPI.downloadBookFromUrl(url, name, vol);
      ToasterHandler(t('downloaded-successfully'), 'success');
      setDownloadPath(path);
      setProgress(100);
    } catch (err) {
      ToasterHandler(t('download-failed'), 'error');
      Logger.error(err);
    } finally {
      setDownloadStarted(false);
      if (progressIntervalRef.current) {
        clearInterval(progressIntervalRef.current);
        progressIntervalRef.current = null;
      }
    }
  }

  function openInViewer() {
    if (downloadPath) {
      localStorage.setItem('currentBook', downloadPath);
      window.location.href = '/viewer';
    }
  }

  return (
    <div className="max-w-lg space-y-4 py-4">
      <p className="text-sm text-destructive">{t('downloaderSpeech')}</p>
      <div className="space-y-3">
        <div className="space-y-1">
          <Label htmlFor="dl-name">{t('nameOfTheSeries')}</Label>
          <Input id="dl-name" ref={nameRef} />
        </div>
        <div className="space-y-1">
          <Label htmlFor="dl-vol">{t('chapterVolume')}</Label>
          <Input id="dl-vol" ref={volRef} />
        </div>
        <div className="space-y-1">
          <Label htmlFor="dl-url">{t('url')}</Label>
          <Input id="dl-url" ref={urlRef} />
        </div>
      </div>
      <div className="space-y-2">
        <Button onClick={() => downloader()} disabled={downloadStarted}>
          {downloadStarted ? t('loading') + '...' : t('startDownload')}
        </Button>
        {downloadStarted && (
          <div className="space-y-2">
            <Progress value={progress} className="mt-2" />
            <p className="text-sm text-muted-foreground">{progressMessage}</p>
          </div>
        )}
        {downloadPath && (
          <Button variant="outline" onClick={openInViewer}>
            {t('openDL')}
          </Button>
        )}
      </div>
    </div>
  );
}

export default function DownloadersWrapperPage({
  CosmicComicsTemp,
}: {
  CosmicComicsTemp: string;
}) {
  const { t } = useTranslation();
  const [plugins, setPlugins] = React.useState<
    PluginAPI.InstalledPlugin[] | null
  >(null);
  const [managing, setManaging] = React.useState(false);
  const [hidden, setHidden] = React.useState(hiddenBuiltIns);
  const [chosen, setChosen] = React.useState<string | null>(null);

  const load = React.useCallback(
    () =>
      PluginAPI.listPlugins()
        .then(setPlugins)
        .catch((e) => {
          setPlugins([]);
          ToasterHandler(String(e), 'error');
        }),
    []
  );
  React.useEffect(() => {
    void load();
  }, [load]);

  const hide = (id: string, on: boolean) => {
    const ids = on ? [...hidden, id] : hidden.filter((h) => h !== id);
    setHidden(ids);
    saveHiddenBuiltIns(ids);
  };

  const screens: Record<string, React.ReactNode> = {
    marvel: <MarvelUnlimitedDownloader CosmicComicsTemp={CosmicComicsTemp} />,
    getcomics: <GetComicsDownloader CosmicComicsTemp={CosmicComicsTemp} />,
    dc: <DCInfiniteDownloader CosmicComicsTemp={CosmicComicsTemp} />,
    viz: <VizDownloader CosmicComicsTemp={CosmicComicsTemp} />,
  };
  const tabs = [
    ...(plugins ?? [])
      .filter((p) => p.enabled)
      .map((plugin) => ({
        id: `plugin:${plugin.id}`,
        name: plugin.name,
        // A change of version or of settings starts it afresh.
        screen: (
          <PluginDownloader
            key={plugin.version + JSON.stringify(plugin.values)}
            plugin={plugin}
          />
        ),
      })),
    ...BUILT_IN.filter((b) => !hidden.includes(b.id)).map(({ id, name }) => ({
      id,
      name,
      screen: screens[id],
    })),
    { id: 'url', name: t('URL Downloader'), screen: <UrlDownloaderTab /> },
  ];
  const current = tabs.some((tab) => tab.id === chosen) ? chosen! : tabs[0].id;

  return (
    <div className="w-full space-y-4">
      <div className="flex items-center justify-between gap-2">
        <h1 className="text-2xl font-bold">{t('downloaders')}</h1>
        <Button variant="outline" onClick={() => setManaging(true)}>
          <Puzzle className="size-4" />
          {t('plugin_manage')}
        </Button>
      </div>
      <PluginManager
        open={managing}
        onOpenChange={setManaging}
        plugins={plugins ?? []}
        onChanged={load}
        builtIn={BUILT_IN}
        hidden={hidden}
        onHide={hide}
      />
      {plugins && (
        <Tabs value={current} onValueChange={setChosen}>
          <TabsList className="flex-wrap h-auto gap-1">
            {tabs.map((tab) => (
              <TabsTrigger key={tab.id} value={tab.id}>
                {tab.name}
              </TabsTrigger>
            ))}
          </TabsList>
          {tabs.map((tab) => (
            <TabsContent key={tab.id} value={tab.id}>
              {tab.screen}
            </TabsContent>
          ))}
        </Tabs>
      )}
    </div>
  );
}
