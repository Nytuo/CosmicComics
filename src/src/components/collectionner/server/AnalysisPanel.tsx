import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Download } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Progress } from '@/components/ui/progress.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import { languageName, OCR_LANGUAGES } from '@/lib/ocr/readPage.ts';
import type {
  AnalysisSettings,
  AnalysisStatus,
  ServerApi,
  ServerLibrary,
} from '@/API/CosmicAPI';

const POLL_MS = 1500;
/** Radix selects cannot hold an empty value. */
const SAME = 'same';
const NONE = 'none';

/** What the server works out from the pages ahead of the readers. */
export default function AnalysisPanel({ api }: { api: ServerApi }) {
  const { t, i18n } = useTranslation();
  const [settings, setSettings] = React.useState<AnalysisSettings | null>(null);
  const [status, setStatus] = React.useState<AnalysisStatus | null>(null);
  const [libraries, setLibraries] = React.useState<ServerLibrary[]>([]);

  React.useEffect(() => {
    Promise.all([api.analysisSettings(), api.libraries()]).then(
      ([loaded, list]) => {
        setSettings(loaded);
        setLibraries(list);
      },
      (e) => ToasterHandler(String(e), 'error')
    );
  }, [api]);

  // The work starts on its own after a scan: always worth a look.
  React.useEffect(() => {
    const poll = () => api.analysisStatus().then(setStatus, () => {});
    poll();
    const timer = window.setInterval(poll, POLL_MS);
    return () => window.clearInterval(timer);
  }, [api]);

  if (!settings || !status) return null;

  const save = async (patch: Partial<AnalysisSettings>) => {
    const next = { ...settings, ...patch };
    setSettings(next);
    try {
      await api.saveAnalysisSettings(next);
    } catch (e) {
      setSettings(settings);
      ToasterHandler(String(e), 'error');
    }
  };

  const { model, languages } = status;
  const canRead = languages.length > 0;
  const nameOf = (id: string) => {
    const known = OCR_LANGUAGES.find((l) => l.id === id);
    return (known && languageName(known.code, i18n.language)) || id;
  };
  const languageItems = languages.map((id) => (
    <SelectItem key={id} value={id}>
      {nameOf(id)}
    </SelectItem>
  ));

  return (
    <div className="space-y-4">
      <div className="space-y-4 rounded-md border p-3">
        <div className="flex items-center justify-between gap-4">
          <div>
            <Label htmlFor="srv-panels">{t('analysis_panels')}</Label>
            <p className="text-xs text-muted-foreground">
              {t('analysis_panels_hint')}
            </p>
          </div>
          <Switch
            id="srv-panels"
            checked={settings.panels}
            onCheckedChange={(panels) => save({ panels })}
          />
        </div>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <Label htmlFor="srv-engine">{t('analysis_engine')}</Label>
          <Select
            value={settings.engine}
            onValueChange={(engine) =>
              save({ engine: engine as AnalysisSettings['engine'] })
            }
          >
            <SelectTrigger id="srv-engine" className="w-full sm:w-96">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="simple">
                {t('analysis_engine_simple')}
              </SelectItem>
              <SelectItem value="ai">{t('analysis_engine_ai')}</SelectItem>
            </SelectContent>
          </Select>
        </div>
        {settings.engine === 'ai' && !model.installed && (
          <div className="space-y-2 text-sm">
            {model.downloading ? (
              <>
                <Progress value={model.percent} />
                <p className="text-xs text-muted-foreground">
                  {t('analysis_model_downloading', { percent: model.percent })}
                </p>
              </>
            ) : (
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-xs text-muted-foreground">
                  {t('analysis_model_missing')}
                </p>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() =>
                    api
                      .downloadPanelModel()
                      .catch((e) => ToasterHandler(String(e), 'error'))
                  }
                >
                  <Download className="mr-2 h-4 w-4" />
                  {t('analysis_model_download')}
                </Button>
              </div>
            )}
          </div>
        )}
        {settings.engine === 'ai' && model.error && (
          <p className="text-xs text-destructive">{model.error}</p>
        )}
      </div>

      <div className="space-y-4 rounded-md border p-3">
        <div className="flex items-center justify-between gap-4">
          <div>
            <Label htmlFor="srv-text">{t('analysis_text')}</Label>
            <p className="text-xs text-muted-foreground">
              {t(canRead ? 'analysis_text_hint' : 'analysis_no_tesseract')}
            </p>
          </div>
          <Switch
            id="srv-text"
            checked={settings.text}
            disabled={!canRead && !settings.text}
            onCheckedChange={(text) => save({ text })}
          />
        </div>
        {settings.text && canRead && (
          <>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Label htmlFor="srv-language">{t('analysis_language')}</Label>
              <Select
                value={settings.language}
                onValueChange={(language) => save({ language })}
              >
                <SelectTrigger id="srv-language" className="w-52">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>{languageItems}</SelectContent>
              </Select>
            </div>
            {libraries.length > 1 && (
              <div className="space-y-2">
                <p className="text-sm font-medium">
                  {t('analysis_per_library')}
                </p>
                {libraries.map((library) => (
                  <div
                    key={library.id}
                    className="flex flex-wrap items-center justify-between gap-2"
                  >
                    <Label htmlFor={`srv-lang-${library.id}`}>
                      {library.name}
                    </Label>
                    <Select
                      value={
                        settings.libraries[library.id] === ''
                          ? NONE
                          : (settings.libraries[library.id] ?? SAME)
                      }
                      onValueChange={(value) => {
                        const next = { ...settings.libraries };
                        if (value === SAME) delete next[library.id];
                        else next[library.id] = value === NONE ? '' : value;
                        save({ libraries: next });
                      }}
                    >
                      <SelectTrigger
                        id={`srv-lang-${library.id}`}
                        className="w-52"
                      >
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value={SAME}>
                          {t('analysis_language_default')}
                        </SelectItem>
                        <SelectItem value={NONE}>
                          {t('analysis_language_none')}
                        </SelectItem>
                        {languageItems}
                      </SelectContent>
                    </Select>
                  </div>
                ))}
              </div>
            )}
          </>
        )}
      </div>

      {(settings.panels || settings.text) && (
        <div className="space-y-2 text-sm">
          {status.running ? (
            <>
              <Progress
                value={status.total ? (status.done * 100) / status.total : 0}
              />
              <p className="truncate text-xs text-muted-foreground">
                {t('analysis_progress', {
                  done: status.done,
                  total: status.total,
                })}
                {status.current &&
                  ` · ${status.current} · ${t('analysis_page', {
                    page: status.page + 1,
                    pages: status.pages,
                  })}`}
              </p>
            </>
          ) : (
            status.finished_at && (
              <p className="text-xs text-muted-foreground">
                {t('analysis_done', { done: status.done })}
              </p>
            )
          )}
          {status.errors.slice(0, 5).map((error) => (
            <p key={error} className="text-xs text-destructive">
              {error}
            </p>
          ))}
        </div>
      )}
    </div>
  );
}
