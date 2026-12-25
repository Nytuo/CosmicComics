import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import type { ScanSettings, ServerApi } from '@/API/CosmicAPI';

/** Minutes offered as they are. Anything else is a custom time. */
const PRESETS = [0, 15, 60, 360, 1440];

/** When the server looks for new books. Saved as soon as it changes. */
export default function ScanSettingsForm({ api }: { api: ServerApi }) {
  const { t } = useTranslation();
  const [settings, setSettings] = React.useState<ScanSettings | null>(null);
  const [custom, setCustom] = React.useState<string | null>(null);

  React.useEffect(() => {
    // Servers older than this setting do not know the command.
    api.scanSettings().then(
      (loaded) => {
        setSettings(loaded);
        if (!PRESETS.includes(loaded.interval_minutes)) {
          setCustom(String(loaded.interval_minutes));
        }
      },
      () => {}
    );
  }, [api]);

  if (!settings) return null;

  const save = async (patch: Partial<ScanSettings>) => {
    const next = { ...settings, ...patch };
    setSettings(next);
    try {
      await api.saveScanSettings(next);
    } catch (e) {
      setSettings(settings);
      ToasterHandler(String(e), 'error');
    }
  };

  const saveCustom = () => {
    const minutes = Math.round(Number(custom));
    if (minutes >= 1 && minutes !== settings.interval_minutes) {
      save({ interval_minutes: minutes });
    }
  };

  const label = (minutes: number) => {
    if (minutes === 0) return t('scan_interval_off');
    return minutes < 60
      ? t('scan_interval_minutes', { count: minutes })
      : t('scan_interval_hours', { count: minutes / 60 });
  };

  return (
    <div className="space-y-4 rounded-md border p-3">
      <div className="flex items-center justify-between gap-4">
        <div>
          <Label htmlFor="srv-scan-watch">{t('scan_watch')}</Label>
          <p className="text-xs text-muted-foreground">
            {t('scan_watch_hint')}
          </p>
        </div>
        <Switch
          id="srv-scan-watch"
          checked={settings.watch}
          onCheckedChange={(watch) => save({ watch })}
        />
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Label htmlFor="srv-scan-interval">{t('scan_interval')}</Label>
        <div className="flex items-center gap-2">
          {custom !== null && (
            <>
              <Input
                type="number"
                min={1}
                max={43200}
                className="w-24"
                aria-label={t('scan_interval_custom')}
                value={custom}
                onChange={(e) => setCustom(e.target.value)}
                onBlur={saveCustom}
                onKeyDown={(e) => e.key === 'Enter' && saveCustom()}
              />
              <span className="text-sm text-muted-foreground">min</span>
            </>
          )}
          <Select
            value={
              custom !== null ? 'custom' : String(settings.interval_minutes)
            }
            onValueChange={(value) => {
              if (value === 'custom') {
                setCustom(String(settings.interval_minutes || 30));
                return;
              }
              setCustom(null);
              save({ interval_minutes: Number(value) });
            }}
          >
            <SelectTrigger id="srv-scan-interval" className="w-44">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {PRESETS.map((minutes) => (
                <SelectItem key={minutes} value={String(minutes)}>
                  {label(minutes)}
                </SelectItem>
              ))}
              <SelectItem value="custom">
                {t('scan_interval_custom')}
              </SelectItem>
            </SelectContent>
          </Select>
        </div>
      </div>
    </div>
  );
}
