import { useTranslation } from 'react-i18next';
import { Label } from '@/components/ui/label.tsx';
import { NativeSelect } from '@/components/ui/native-select.tsx';
import { Slider } from '@/components/ui/slider.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import {
  FONTS,
  LIMITS,
  THEMES,
  type EpubSettings,
  type FontName,
  type ThemeName,
} from './settings.ts';

export default function SettingsPanel({
  settings,
  onChange,
}: {
  settings: EpubSettings;
  onChange: (change: Partial<EpubSettings>) => void;
}) {
  const { t } = useTranslation();
  const sliders = [
    ['fontSize', `${settings.fontSize}%`],
    [
      'lineHeight',
      settings.lineHeight > 0
        ? settings.lineHeight.toFixed(1)
        : t('epub_font_original'),
    ],
    ['margin', `${settings.margin}%`],
  ] as const;

  return (
    <div className="space-y-6 px-4 pb-6">
      <div
        role="radiogroup"
        aria-label={t('epub_theme')}
        className="grid grid-cols-4 gap-2"
      >
        {(Object.keys(THEMES) as ThemeName[]).map((name) => (
          <button
            key={name}
            type="button"
            role="radio"
            aria-checked={settings.theme === name}
            aria-label={t(`epub_theme_${name}`)}
            title={t(`epub_theme_${name}`)}
            onClick={() => onChange({ theme: name })}
            className="h-12 rounded-md border text-lg aria-checked:ring-2 aria-checked:ring-primary aria-checked:ring-offset-2 aria-checked:ring-offset-background"
            style={{ background: THEMES[name].bg, color: THEMES[name].fg }}
          >
            Aa
          </button>
        ))}
      </div>
      <div className="space-y-2">
        <Label htmlFor="epub-font">{t('epub_font')}</Label>
        <NativeSelect
          id="epub-font"
          value={settings.font}
          onChange={(e) => onChange({ font: e.target.value as FontName })}
        >
          {(Object.keys(FONTS) as FontName[]).map((name) => (
            <option key={name} value={name}>
              {t(`epub_font_${name}`)}
            </option>
          ))}
        </NativeSelect>
      </div>
      {sliders.map(([name, shown]) => (
        <div key={name} className="space-y-3">
          <div className="flex justify-between text-sm">
            <Label id={`epub-${name}`}>{t(`epub_${name}`)}</Label>
            <span className="text-muted-foreground tabular-nums">{shown}</span>
          </div>
          <Slider
            aria-labelledby={`epub-${name}`}
            {...LIMITS[name]}
            // Below 1, lines would overlap: the first step is "as the book".
            value={[settings[name]]}
            onValueChange={([value]) =>
              onChange({
                [name]:
                  name === 'lineHeight' && value > 0 && value < 1
                    ? settings.lineHeight > 0 && value < settings.lineHeight
                      ? 0
                      : 1
                    : Math.round(value * 10) / 10,
              })
            }
          />
        </div>
      ))}
      {(['justify', 'scroll', 'twoColumns'] as const).map((name) => (
        <div key={name} className="flex items-center justify-between gap-4">
          <Label htmlFor={`epub-${name}`}>{t(`epub_${name}`)}</Label>
          <Switch
            id={`epub-${name}`}
            checked={settings[name]}
            disabled={name === 'twoColumns' && settings.scroll}
            onCheckedChange={(checked) => onChange({ [name]: checked })}
          />
        </div>
      ))}
    </div>
  );
}
