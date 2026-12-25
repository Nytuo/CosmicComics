import * as React from 'react';
import * as Dialog from '@radix-ui/react-dialog';
import { useTranslation } from 'react-i18next';
import { Copy, Languages, X } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { NativeSelect } from '@/components/ui/native-select.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import * as TextAPI from '@/API/TextAPI';
import { canEdit } from '@/lib/backend';
import { fetchPicture } from '@/lib/ocr/bookImages.ts';
import {
  OCR_LANGUAGES,
  languageName,
  languageOf,
  readPage,
  saveLanguage,
  savedLanguage,
  stopReading,
} from '@/lib/ocr/readPage.ts';
import { cn } from '@/lib/utils.ts';

const TARGET_KEY = 'ocr.translateTo';
const TARGETS = [
  'en',
  'fr',
  'de',
  'es',
  'it',
  'pt',
  'nl',
  'pl',
  'ru',
  'ja',
  'ko',
  'zh',
];

interface PageTextViewProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Address of the page. */
  src: string | undefined;
  page: number;
  /** Where what is read is kept; `null` for a book of no library. */
  bookId: string | null;
}

type Reading =
  | { state: 'reading' }
  | { state: 'read'; blocks: TextAPI.TextBlock[] }
  | { state: 'failed'; error: string };

type Translation = { text?: string; error?: string };

/** The page with its bubbles to tap: each shows its words, translated. */
export default function PageTextView(props: PageTextViewProps) {
  const { t } = useTranslation();
  return (
    <Dialog.Root open={props.open} onOpenChange={props.onOpenChange}>
      <Dialog.Portal>
        <Dialog.Content className="fixed inset-0 z-[70] flex flex-col bg-black text-white outline-none">
          <Dialog.Title className="sr-only">{t('page_text')}</Dialog.Title>
          <Dialog.Description className="sr-only">
            {t('page_text_hint')}
          </Dialog.Description>
          {props.open && props.src && (
            <Content
              key={`${props.page}:${props.src}`}
              {...props}
              src={props.src}
            />
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Content({
  onOpenChange,
  src,
  page,
  bookId,
}: PageTextViewProps & { src: string }) {
  const { t, i18n } = useTranslation();
  const [lang, setLang] = React.useState(savedLanguage);
  const [target, setTarget] = React.useState(() => {
    const own = i18n.language.split('-')[0];
    return (
      localStorage.getItem(TARGET_KEY) ?? (TARGETS.includes(own) ? own : 'en')
    );
  });
  const [reading, setReading] = React.useState<Reading>({ state: 'reading' });
  const [chosen, setChosen] = React.useState<number | null>(null);
  const [said, setSaid] = React.useState<Record<string, Translation>>({});

  React.useEffect(() => {
    const stop = new AbortController();
    setReading({ state: 'reading' });
    setChosen(null);
    const read = async () => {
      const kept = bookId
        ? await TextAPI.getPageText(bookId, page).catch(() => null)
        : null;
      if (kept?.lang === lang) return kept.blocks;
      const found = await readPage(await fetchPicture(src), lang, stop.signal);
      if (bookId && canEdit(bookId)) {
        TextAPI.savePageText(bookId, page, found).catch(() => {});
      }
      return found.blocks;
    };
    read()
      .then((blocks) => {
        if (!stop.signal.aborted) setReading({ state: 'read', blocks });
      })
      .catch((e) => {
        if (!stop.signal.aborted) {
          setReading({ state: 'failed', error: String(e?.message ?? e) });
        }
      });
    return () => stop.abort();
  }, [src, page, bookId, lang]);

  React.useEffect(() => () => void stopReading(), []);

  const blocks = reading.state === 'read' ? reading.blocks : [];
  const block = chosen === null ? undefined : blocks[chosen];
  const key = block ? `${lang}>${target}:${block.text}` : '';
  const translation = said[key];

  React.useEffect(() => {
    if (!block || translation) return;
    let alive = true;
    const flat = languageOf(lang).vertical
      ? block.text.replace(/\s+/g, '')
      : block.text.replace(/-\n/g, '').replace(/\s+/g, ' ');
    TextAPI.translate([flat], languageOf(lang).code, target)
      .then(([text]) => ({ text }))
      .catch((e): Translation => ({ error: String(e?.message ?? e) }))
      .then((result) => {
        if (alive) setSaid((all) => ({ ...all, [key]: result }));
      });
    return () => {
      alive = false;
    };
  }, [block, translation, key, lang, target]);

  return (
    <>
      <div className="flex items-center gap-2 px-3 pt-[max(0.5rem,env(safe-area-inset-top))] pb-2">
        <Languages className="size-5 shrink-0" aria-hidden />
        <NativeSelect
          aria-label={t('page_text_language')}
          value={lang}
          onChange={(e) => {
            saveLanguage(e.target.value);
            setLang(e.target.value);
          }}
        >
          {OCR_LANGUAGES.map((l) => (
            <option key={l.id} value={l.id} className="text-black">
              {languageName(l.code, i18n.language)}
            </option>
          ))}
        </NativeSelect>
        <span aria-hidden>→</span>
        <NativeSelect
          aria-label={t('page_text_translate_to')}
          value={target}
          onChange={(e) => {
            localStorage.setItem(TARGET_KEY, e.target.value);
            setTarget(e.target.value);
          }}
        >
          {TARGETS.map((code) => (
            <option key={code} value={code} className="text-black">
              {languageName(code, i18n.language)}
            </option>
          ))}
        </NativeSelect>
        <Button
          variant="ghost"
          size="icon"
          className="ml-auto"
          aria-label={t('close')}
          onClick={() => onOpenChange(false)}
        >
          <X className="size-5" />
        </Button>
      </div>

      <div className="flex min-h-0 flex-1 items-center justify-center overflow-hidden p-2">
        <div className="relative flex max-h-full max-w-full">
          <img
            src={src}
            alt=""
            className="max-h-[calc(100dvh-14rem)] max-w-full object-contain"
          />
          {blocks.map((b, i) => (
            <button
              key={i}
              type="button"
              aria-label={b.text}
              aria-pressed={i === chosen}
              onClick={() => setChosen(i)}
              className={cn(
                'absolute rounded-md outline-2 outline-secondary/80 transition-colors',
                i === chosen ? 'bg-secondary/30' : 'hover:bg-secondary/20'
              )}
              style={{
                left: `${b.x * 100}%`,
                top: `${b.y * 100}%`,
                width: `${b.w * 100}%`,
                height: `${b.h * 100}%`,
              }}
            />
          ))}
        </div>
      </div>

      <div
        aria-live="polite"
        className="h-40 shrink-0 overflow-y-auto border-t border-white/15 bg-neutral-900 px-4 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] text-sm"
      >
        {reading.state === 'reading' ? (
          <p className="flex items-center gap-2 text-white/70">
            <Spinner className="size-4" />
            {t('page_text_reading')}
          </p>
        ) : reading.state === 'failed' ? (
          <p className="text-red-300">{reading.error}</p>
        ) : !block ? (
          <p className="text-white/70">
            {t(blocks.length > 0 ? 'page_text_hint' : 'page_text_none')}
          </p>
        ) : (
          <div className="mx-auto max-w-2xl space-y-2">
            {!translation ? (
              <Spinner className="size-4" />
            ) : translation.error ? (
              <p className="text-red-300">{translation.error}</p>
            ) : (
              <p className="text-base select-text">{translation.text}</p>
            )}
            <div className="flex items-start gap-2 text-white/60">
              <p className="flex-1 whitespace-pre-line select-text">
                {block.text}
              </p>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t('copy')}
                onClick={() => navigator.clipboard?.writeText(block.text)}
              >
                <Copy className="size-4" />
              </Button>
            </div>
          </div>
        )}
      </div>
    </>
  );
}
