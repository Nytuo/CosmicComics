import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { ClipboardCopy, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Textarea } from '@/components/ui/textarea.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import type { Annotation } from '@/API/AnnotationsAPI';
import { COLORS, DEFAULT_COLOR } from './useAnnotations.ts';

/** The notes as text, to paste in another app. */
export function toMarkdown(title: string, notes: Annotation[]): string {
  const lines = [`# ${title}`];
  let chapter = '';
  for (const note of notes) {
    if (note.chapter && note.chapter !== chapter) {
      chapter = note.chapter;
      lines.push(`## ${chapter}`);
    }
    lines.push(`> ${note.quote.replace(/\s*\n\s*/g, '\n> ')}`);
    if (note.text) lines.push(note.text);
  }
  return lines.join('\n\n') + '\n';
}

export function ColorPicker({
  value,
  onPick,
}: {
  value?: string;
  onPick: (color: string) => void;
}) {
  const { t } = useTranslation();
  return Object.entries(COLORS).map(([name, color]) => (
    <button
      key={name}
      type="button"
      aria-label={t(`epub_color_${name}`)}
      title={t(`epub_color_${name}`)}
      aria-pressed={value === name}
      onClick={() => onPick(name)}
      className="size-7 shrink-0 rounded-full border-2 border-transparent aria-pressed:border-foreground"
      style={{ background: color }}
    />
  ));
}

export default function NotesPanel({
  title,
  notes,
  opened,
  onGo,
  onSave,
  onRemove,
}: {
  title: string;
  /** In the order of the book. */
  notes: Annotation[];
  /** The note to write in, if any. */
  opened: string | null;
  onGo: (place: string) => void;
  onSave: (note: Annotation) => void;
  onRemove: (id: string) => void;
}) {
  const { t } = useTranslation();
  const openedItem = React.useRef<HTMLLIElement>(null);
  React.useEffect(() => {
    openedItem.current?.scrollIntoView({ block: 'center' });
  }, [opened]);

  if (notes.length === 0) {
    return (
      <p className="px-4 text-sm text-muted-foreground">
        {t('epub_notes_empty')}
      </p>
    );
  }
  return (
    <div className="space-y-4 px-4 pb-6">
      <Button
        variant="outline"
        size="sm"
        onClick={() =>
          navigator.clipboard.writeText(toMarkdown(title, notes)).then(
            () => ToasterHandler(t('server_copied'), 'success'),
            (e) => ToasterHandler(String(e), 'error')
          )
        }
      >
        <ClipboardCopy className="h-4 w-4" />
        {t('epub_notes_copy')}
      </Button>
      <ul className="space-y-4">
        {notes.map((note) => (
          <li
            key={note.id}
            ref={note.id === opened ? openedItem : undefined}
            className="space-y-2 rounded-lg border p-3"
          >
            {note.chapter && (
              <p className="text-xs text-muted-foreground">{note.chapter}</p>
            )}
            <button
              type="button"
              className="line-clamp-6 w-full border-l-4 pl-3 text-left text-sm hover:underline"
              style={{
                borderColor: COLORS[note.color] ?? COLORS[DEFAULT_COLOR],
              }}
              onClick={() => onGo(note.place)}
            >
              {note.quote}
            </button>
            <Textarea
              key={`${note.id}:${note.text}`}
              defaultValue={note.text}
              autoFocus={note.id === opened}
              placeholder={t('epub_note_placeholder')}
              aria-label={t('epub_note_placeholder')}
              className="min-h-10"
              onBlur={(e) =>
                e.target.value.trim() !== note.text &&
                onSave({ ...note, text: e.target.value.trim() })
              }
            />
            <div className="flex items-center gap-2">
              <ColorPicker
                value={note.color}
                onPick={(color) => onSave({ ...note, color })}
              />
              <Button
                variant="ghost"
                size="icon"
                className="ml-auto"
                aria-label={t('DELETE')}
                onClick={() => onRemove(note.id)}
              >
                <Trash2 className="h-4 w-4" />
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
