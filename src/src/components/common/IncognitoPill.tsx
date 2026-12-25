import { VenetianMask, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useIncognito } from '@/lib/incognito.ts';

/** Reminds that nothing is being saved, and stops it. */
export default function IncognitoPill() {
  const { t } = useTranslation();
  const [on, setOn] = useIncognito();
  if (!on) return null;
  return (
    <button
      type="button"
      onClick={() => setOn(false)}
      title={t('incognito_stop')}
      aria-label={t('incognito_stop')}
      className="fixed top-[calc(env(safe-area-inset-top)+0.75rem)] right-4 z-40 flex items-center gap-2 rounded-full bg-foreground px-3 py-1.5 text-xs font-medium text-background shadow-lg"
    >
      <VenetianMask className="size-4" />
      {t('incognito')}
      <X className="size-3.5" />
    </button>
  );
}
