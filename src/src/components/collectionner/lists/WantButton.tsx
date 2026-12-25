import * as React from 'react';
import { BookmarkCheck, BookmarkPlus } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { isWanted, setWanted } from '@/lib/wantToRead.ts';

/** Puts an item on the list of what to read next, or takes it off. */
export default function WantButton({
  item,
}: {
  item: DisplayBook | DisplaySeries;
}) {
  const { t } = useTranslation();
  const [wanted, setShown] = React.useState(false);
  const [busy, setBusy] = React.useState(false);
  const known = /^(book|series):/.test(item.id);

  React.useEffect(() => {
    if (!known) return;
    let alive = true;
    isWanted(item.id).then(
      (is) => alive && setShown(is),
      () => {}
    );
    return () => {
      alive = false;
    };
  }, [item.id, known]);

  if (!known) return null;

  const toggle = async () => {
    setBusy(true);
    try {
      await setWanted([item], !wanted);
      setShown(!wanted);
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const Icon = wanted ? BookmarkCheck : BookmarkPlus;
  return (
    <Button
      variant={wanted ? 'secondary' : 'outline'}
      size="sm"
      className="gap-1.5"
      aria-pressed={wanted}
      disabled={busy}
      onClick={toggle}
    >
      <Icon className="h-4 w-4" />
      {t('want_to_read')}
    </Button>
  );
}
