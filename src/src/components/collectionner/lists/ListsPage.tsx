import * as React from 'react';
import { useTranslation } from 'react-i18next';
import {
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  BookmarkCheck,
  CheckCircle2,
  FileDown,
  FileUp,
  ListOrdered,
  Pencil,
  Play,
  Plus,
  Trash2,
  Users,
  X,
} from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import { Textarea } from '@/components/ui/textarea.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { NativeSelect } from '@/components/ui/native-select.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import MobileCard from '@/components/mobile/MobileCard.tsx';
import VirtualizedCardGrid from '../card/VirtualizedCardGrid.tsx';
import * as ListsAPI from '@/API/ListsAPI';
import * as TauriAPI from '@/API/TauriAPI';
import { knownCosmicServers, serverOf } from '@/lib/backend';
import { IS_WEB } from '@/lib/platform';
import { usePlatform } from '@/hooks/use-platform.ts';
import { resolveImageUrl } from '@/utils/imageUrl.ts';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { isBookItem } from '../home/libraryIndex.ts';

type Item = DisplayBook | DisplaySeries;
type Items = Map<string, Item>;

const isRead = (item: Item) =>
  isBookItem(item)
    ? item.read
    : item.book_count > 0 && item.read_count >= item.book_count;

const readFile = (file: File) => file.text();

/** Name, description and visibility of a list, new or not. */
function ListForm({
  list,
  onClose,
  onSaved,
}: {
  list: ListsAPI.BookList | null;
  onClose: () => void;
  onSaved: (list: ListsAPI.BookList) => void;
}) {
  const { t } = useTranslation();
  const servers = knownCosmicServers();
  const [name, setName] = React.useState(list?.name ?? '');
  const [description, setDescription] = React.useState(list?.description ?? '');
  const [ordered, setOrdered] = React.useState(list?.ordered ?? true);
  const [shared, setShared] = React.useState(list?.public ?? false);
  const [kobo, setKobo] = React.useState(list?.kobo ?? false);
  const [server, setServer] = React.useState(serverOf(list?.id) ?? '');
  const [busy, setBusy] = React.useState(false);
  const canShare = IS_WEB || server !== '';

  const save = async (event: React.FormEvent) => {
    event.preventDefault();
    setBusy(true);
    try {
      const draft = {
        ...list,
        name,
        description,
        ordered,
        public: canShare && shared,
        kobo: canShare && kobo,
      };
      onSaved(await ListsAPI.saveList(draft, server || null));
    } catch (e) {
      ToasterHandler(String(e), 'error');
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{list ? list.name : t('list_new')}</DialogTitle>
          <DialogDescription>{t('list_form_hint')}</DialogDescription>
        </DialogHeader>
        <form onSubmit={save} className="space-y-4">
          <div className="space-y-2">
            <Label htmlFor="list-name">{t('list_name')}</Label>
            <Input
              id="list-name"
              value={name}
              onChange={(e) => setName(e.target.value)}
              maxLength={200}
              required
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="list-desc">{t('description')}</Label>
            <Textarea
              id="list-desc"
              value={description}
              onChange={(e) => setDescription(e.target.value)}
            />
          </div>
          {!list && servers.length > 0 && (
            <div className="space-y-2">
              <Label htmlFor="list-where">{t('list_where')}</Label>
              <NativeSelect
                id="list-where"
                value={server}
                onChange={(e) => setServer(e.target.value)}
              >
                <option value="">{t('filter_source_local')}</option>
                {servers.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                  </option>
                ))}
              </NativeSelect>
            </div>
          )}
          <div className="flex items-center justify-between gap-4">
            <Label htmlFor="list-order">{t('list_ordered')}</Label>
            <Switch
              id="list-order"
              checked={ordered}
              onCheckedChange={setOrdered}
            />
          </div>
          {canShare && (
            <div className="flex items-center justify-between gap-4">
              <Label htmlFor="list-share">{t('list_public')}</Label>
              <Switch
                id="list-share"
                checked={shared}
                onCheckedChange={setShared}
              />
            </div>
          )}
          {canShare && (
            <div className="flex items-center justify-between gap-4">
              <Label htmlFor="list-kobo">{t('list_kobo')}</Label>
              <Switch id="list-kobo" checked={kobo} onCheckedChange={setKobo} />
            </div>
          )}
          <div className="flex justify-end gap-2">
            <Button type="button" variant="outline" onClick={onClose}>
              {t('cancel')}
            </Button>
            <Button type="submit" disabled={busy || !name.trim()}>
              {t('save')}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function ListTile({
  list,
  items,
  onOpen,
}: {
  list: ListsAPI.BookList;
  items: Items;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  const found = list.entries.flatMap((e) => items.get(e.item ?? '') ?? []);
  const read = found.filter(isRead).length;
  return (
    <button
      type="button"
      onClick={onOpen}
      className="group space-y-2 rounded-xl border bg-card/60 p-3 text-left transition-colors hover:bg-accent"
    >
      <div className="grid aspect-3/2 grid-cols-3 gap-1 overflow-hidden rounded-lg bg-muted">
        {found.slice(0, 3).map((item, i) => (
          <img
            key={i}
            src={resolveImageUrl(item.cover_url)}
            alt=""
            loading="lazy"
            className="size-full object-cover"
          />
        ))}
      </div>
      <p className="flex items-center gap-1.5 text-sm font-medium">
        {list.want ? (
          <BookmarkCheck className="size-4 shrink-0" />
        ) : (
          list.ordered && <ListOrdered className="size-4 shrink-0" />
        )}
        <span className="truncate">{list.name}</span>
        {list.public && (
          <Users className="ml-auto size-3.5 shrink-0 text-muted-foreground" />
        )}
      </p>
      <p className="text-xs text-muted-foreground tabular-nums">
        {t('list_progress', { read, count: list.entries.length })}
      </p>
    </button>
  );
}

/** Collections and reading lists: all of them, or the one that is open. */
export default function ListsPage({
  onOpenBook,
  onOpenSeries,
}: {
  onOpenBook: (book: DisplayBook) => void;
  onOpenSeries: (series: DisplaySeries) => void;
}) {
  const { t } = useTranslation();
  const [lists, setLists] = React.useState<ListsAPI.BookList[] | null>(null);
  const [items, setItems] = React.useState<Items>(new Map());
  const [openId, setOpenId] = React.useState<string | null>(() =>
    sessionStorage.getItem('lists.open')
  );
  const [editing, setEditing] = React.useState<
    ListsAPI.BookList | 'new' | null
  >(null);
  const file = React.useRef<HTMLInputElement>(null);

  const show = (id: string | null) => {
    if (id) sessionStorage.setItem('lists.open', id);
    else sessionStorage.removeItem('lists.open');
    setOpenId(id);
  };

  React.useEffect(() => {
    let alive = true;
    Promise.all([
      ListsAPI.getLists(),
      TauriAPI.getAllBooks(),
      TauriAPI.getAllSeries(),
    ]).then(
      ([all, books, series]) => {
        if (!alive) return;
        setItems(new Map([...books, ...series].map((i) => [i.id, i])));
        setLists(
          all
            .filter((l) => !l.filter)
            .map((l) =>
              l.want && l.mine ? { ...l, name: t('want_to_read') } : l
            )
        );
      },
      (e) => {
        if (!alive) return;
        setLists([]);
        ToasterHandler(String(e), 'error');
      }
    );
    return () => {
      alive = false;
    };
  }, [t]);

  const replace = (list: ListsAPI.BookList) =>
    setLists((all) => [...(all ?? []).filter((l) => l.id !== list.id), list]);

  const importFiles = async (files: FileList | null) => {
    for (const chosen of files ?? []) {
      try {
        const list = await ListsAPI.importCbl(await readFile(chosen));
        replace(list);
        const found = list.entries.filter((e) => e.item).length;
        ToasterHandler(
          t('list_imported', { found, count: list.entries.length }),
          'success'
        );
      } catch (e) {
        ToasterHandler(`${chosen.name}: ${String(e)}`, 'error');
      }
    }
    if (file.current) file.current.value = '';
  };

  if (!lists) {
    return (
      <div className="flex justify-center py-16">
        <Spinner className="size-8" />
      </div>
    );
  }

  const form = editing && (
    <ListForm
      list={editing === 'new' ? null : editing}
      onClose={() => setEditing(null)}
      onSaved={(saved) => {
        replace(saved);
        setEditing(null);
        show(saved.id);
      }}
    />
  );

  const list = lists.find((l) => l.id === openId);
  if (list) {
    return (
      <>
        {form}
        <ListDetails
          list={list}
          items={items}
          onBack={() => show(null)}
          onEdit={() => setEditing(list)}
          onChange={replace}
          onDeleted={() => {
            setLists(lists.filter((l) => l.id !== list.id));
            show(null);
          }}
          onOpen={(item) =>
            isBookItem(item) ? onOpenBook(item) : onOpenSeries(item)
          }
        />
      </>
    );
  }

  const sorted = [...lists].sort(
    (a, b) => Number(b.want) - Number(a.want) || a.name.localeCompare(b.name)
  );
  return (
    <div className="mx-auto w-full max-w-6xl space-y-6">
      {form}
      <div className="flex flex-wrap items-center gap-2">
        <h1 className="mr-auto text-2xl font-semibold max-md:sr-only">
          {t('lists')}
        </h1>
        <input
          ref={file}
          type="file"
          accept=".cbl,text/xml,application/xml"
          multiple
          hidden
          onChange={(e) => importFiles(e.target.files)}
        />
        <Button variant="outline" onClick={() => file.current?.click()}>
          <FileUp className="size-4" />
          {t('list_import')}
        </Button>
        <Button onClick={() => setEditing('new')}>
          <Plus className="size-4" />
          {t('list_new')}
        </Button>
      </div>
      {sorted.length === 0 ? (
        <p className="py-16 text-center text-muted-foreground">
          {t('list_empty')}
        </p>
      ) : (
        <div className="grid grid-cols-2 gap-3 md:grid-cols-3 lg:grid-cols-4">
          {sorted.map((l) => (
            <ListTile
              key={l.id}
              list={l}
              items={items}
              onOpen={() => show(l.id)}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function ListDetails({
  list,
  items,
  onBack,
  onEdit,
  onChange,
  onDeleted,
  onOpen,
}: {
  list: ListsAPI.BookList;
  items: Items;
  onBack: () => void;
  onEdit: () => void;
  onChange: (list: ListsAPI.BookList) => void;
  onDeleted: () => void;
  onOpen: (item: Item) => void;
}) {
  const { t } = useTranslation();
  const platform = usePlatform();
  const [confirming, setConfirming] = React.useState(false);
  const itemOf = (entry: ListsAPI.ListEntry) => items.get(entry.item ?? '');
  const next = list.entries
    .map(itemOf)
    .find((item): item is Item => !!item && !isRead(item));
  const absent = list.entries.filter((entry) => !itemOf(entry)).length;

  const attempt = async (action: () => Promise<unknown>) => {
    try {
      await action();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  };

  const rearrange = (entries: ListsAPI.ListEntry[]) => {
    onChange({ ...list, entries });
    attempt(async () => {
      try {
        await ListsAPI.saveList({ ...list, entries });
      } catch (e) {
        onChange(list);
        throw e;
      }
    });
  };
  const move = (from: number, to: number) => {
    const entries = [...list.entries];
    entries.splice(to, 0, ...entries.splice(from, 1));
    rearrange(entries);
  };
  const remove = (at: number) =>
    rearrange(list.entries.filter((_, i) => i !== at));

  return (
    <div className="mx-auto w-full max-w-6xl space-y-5">
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="ghost" size="sm" onClick={onBack}>
          <ArrowLeft className="size-4" />
          {t('lists')}
        </Button>
        <span className="flex-1" />
        {next && list.ordered && (
          <Button size="sm" onClick={() => onOpen(next)}>
            <Play className="size-4" />
            {t('list_continue')}
          </Button>
        )}
        {!platform.mobile && list.ordered && (
          <Button
            size="sm"
            variant="outline"
            onClick={() => attempt(() => ListsAPI.exportCbl(list))}
          >
            <FileDown className="size-4" />
            {t('list_export')}
          </Button>
        )}
        {list.mine && (
          <>
            <Button size="sm" variant="outline" onClick={onEdit}>
              <Pencil className="size-4" />
              {t('EDIT')}
            </Button>
            <Button
              size="sm"
              variant={confirming ? 'destructive' : 'outline'}
              onBlur={() => setConfirming(false)}
              onClick={() =>
                confirming
                  ? attempt(async () => {
                      await ListsAPI.deleteList(list.id);
                      onDeleted();
                    })
                  : setConfirming(true)
              }
            >
              <Trash2 className="size-4" />
              {t(confirming ? 'list_delete_confirm' : 'DELETE')}
            </Button>
          </>
        )}
      </div>

      <header className="space-y-1">
        <h1 className="text-2xl font-semibold">{list.name}</h1>
        {list.description && (
          <p className="text-sm whitespace-pre-line text-muted-foreground">
            {list.description}
          </p>
        )}
        {absent > 0 && (
          <p className="text-sm text-muted-foreground">
            {t('list_absent', { count: absent })}
          </p>
        )}
      </header>

      {list.entries.length === 0 && (
        <p className="py-10 text-center text-muted-foreground">
          {t('list_no_books')}
        </p>
      )}

      {list.ordered ? (
        <ol className="divide-y rounded-xl border bg-card/60 empty:hidden">
          {list.entries.map((entry, index) => (
            <EntryRow
              key={`${entry.item ?? `${entry.series}#${entry.number}`}:${index}`}
              index={index}
              entry={entry}
              item={itemOf(entry)}
              onOpen={onOpen}
              onUp={
                list.mine && index > 0 ? () => move(index, index - 1) : null
              }
              onDown={
                list.mine && index < list.entries.length - 1
                  ? () => move(index, index + 1)
                  : null
              }
              onRemove={list.mine ? () => remove(index) : null}
            />
          ))}
        </ol>
      ) : (
        <VirtualizedCardGrid
          items={list.entries.flatMap((e) => itemOf(e) ?? [])}
          handleOpenDetails={() => {}}
          rowEstimate={250}
          renderItem={(item) => (
            <MobileCard item={item} onOpen={() => onOpen(item)} />
          )}
        />
      )}
    </div>
  );
}

function EntryRow({
  index,
  entry,
  item,
  onOpen,
  onUp,
  onDown,
  onRemove,
}: {
  index: number;
  entry: ListsAPI.ListEntry;
  item: Item | undefined;
  onOpen: (item: Item) => void;
  onUp: (() => void) | null;
  onDown: (() => void) | null;
  onRemove: (() => void) | null;
}) {
  const { t } = useTranslation();
  const words = `${entry.series}${entry.number ? ` #${entry.number}` : ''}`;
  const tools = [
    { label: t('list_move_up'), icon: ArrowUp, act: onUp },
    { label: t('list_move_down'), icon: ArrowDown, act: onDown },
    { label: t('list_remove'), icon: X, act: onRemove },
  ];
  return (
    <li className="flex items-center gap-3 p-2 pr-3">
      <span className="w-8 shrink-0 text-right text-sm text-muted-foreground tabular-nums">
        {index + 1}
      </span>
      <button
        type="button"
        disabled={!item}
        onClick={() => item && onOpen(item)}
        className="flex min-w-0 flex-1 items-center gap-3 text-left disabled:opacity-50"
      >
        <span className="h-16 w-11 shrink-0 overflow-hidden rounded bg-muted">
          {item && (
            <img
              src={resolveImageUrl(item.cover_url)}
              alt=""
              loading="lazy"
              className="size-full object-cover"
            />
          )}
        </span>
        <span className="min-w-0">
          <span className="line-clamp-2 text-sm font-medium">
            {item?.title ?? words}
          </span>
          <span className="block truncate text-xs text-muted-foreground">
            {item ? words : t('list_not_here')}
          </span>
        </span>
        {item && isRead(item) && (
          <CheckCircle2 className="ml-auto size-4 shrink-0 text-green-500" />
        )}
      </button>
      {onRemove && (
        <span className="flex shrink-0">
          {tools.map(({ label, icon: Icon, act }) => (
            <Button
              key={label}
              variant="ghost"
              size="icon"
              className="size-8"
              title={label}
              aria-label={`${label}: ${words}`}
              disabled={!act}
              onClick={() => act?.()}
            >
              <Icon className="size-4" />
            </Button>
          ))}
        </span>
      )}
    </li>
  );
}
