import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { ListPlus } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Checkbox } from '@/components/ui/checkbox.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as ListsAPI from '@/API/ListsAPI';
import { serverOf } from '@/lib/backend';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { entryFor } from '@/lib/wantToRead.ts';

type Item = DisplayBook | DisplaySeries;

export default function AddToListButton({ item }: { item: Item }) {
  const { t } = useTranslation();
  const [open, setOpen] = React.useState(false);
  // Items added by a downloader page or by hand elsewhere have no such id.
  if (!/^(book|series):/.test(item.id)) return null;
  return (
    <>
      <Button
        variant="outline"
        size="sm"
        className="gap-1.5"
        onClick={() => setOpen(true)}
      >
        <ListPlus className="h-4 w-4" />
        {t('list_add_to')}
      </Button>
      {open && <AddToList item={item} onClose={() => setOpen(false)} />}
    </>
  );
}

function AddToList({ item, onClose }: { item: Item; onClose: () => void }) {
  const { t } = useTranslation();
  // A list holds the books of one library.
  const server = serverOf(item.id);
  const [lists, setLists] = React.useState<ListsAPI.BookList[]>([]);
  const [name, setName] = React.useState('');
  const [ordered, setOrdered] = React.useState(true);
  const [busy, setBusy] = React.useState(false);

  React.useEffect(() => {
    ListsAPI.getLists().then(
      (all) =>
        setLists(
          all.filter(
            (l) => l.mine && !l.filter && !l.want && serverOf(l.id) === server
          )
        ),
      (e) => ToasterHandler(String(e), 'error')
    );
  }, [server]);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    try {
      await action();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const toggle = (list: ListsAPI.BookList, add: boolean) =>
    run(async () => {
      const entries = list.entries.filter((e) => e.item !== item.id);
      if (add) entries.push(await entryFor(item));
      const saved = await ListsAPI.saveList({ ...list, entries });
      setLists((all) => all.map((l) => (l.id === saved.id ? saved : l)));
    });

  const create = (event: React.FormEvent) => {
    event.preventDefault();
    run(async () => {
      const entries = [await entryFor(item)];
      const saved = await ListsAPI.saveList({ name, ordered, entries }, server);
      setLists((all) => [...all, saved]);
      setName('');
    });
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{t('list_add_to')}</DialogTitle>
          <DialogDescription className="truncate">
            {item.title}
          </DialogDescription>
        </DialogHeader>
        <ul className="max-h-64 space-y-1 overflow-y-auto empty:hidden">
          {lists.map((list) => (
            <li key={list.id}>
              <label className="flex cursor-pointer items-center gap-3 rounded-md px-2 py-2 hover:bg-muted">
                <Checkbox
                  disabled={busy}
                  checked={list.entries.some((e) => e.item === item.id)}
                  onCheckedChange={(v) => toggle(list, !!v)}
                />
                <span className="min-w-0 flex-1 truncate text-sm">
                  {list.name}
                </span>
                <span className="text-xs text-muted-foreground">
                  {t(list.ordered ? 'list_reading' : 'list_collection')}
                </span>
              </label>
            </li>
          ))}
        </ul>
        <form onSubmit={create} className="space-y-3 border-t pt-4">
          <div className="flex gap-2">
            <Input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={t('list_new')}
              aria-label={t('list_new')}
              maxLength={200}
            />
            <Button type="submit" disabled={busy || !name.trim()}>
              {t('add')}
            </Button>
          </div>
          <div className="flex items-center justify-between gap-4">
            <Label htmlFor="list-ordered">{t('list_ordered')}</Label>
            <Switch
              id="list-ordered"
              checked={ordered}
              onCheckedChange={setOrdered}
            />
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
