import * as React from 'react';
import { useTranslation } from 'react-i18next';
import {
  BookmarkPlus,
  Check,
  Circle,
  Heart,
  HeartOff,
  ListPlus,
  Lock,
  LockOpen,
  MoreHorizontal,
  RefreshCw,
  Tags,
  Trash2,
  X,
} from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { NativeSelect } from '@/components/ui/native-select.tsx';
import { Progress } from '@/components/ui/progress.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as ListsAPI from '@/API/ListsAPI';
import { canEdit, serverOf } from '@/lib/backend';
import { isBookItem } from '../home/libraryIndex.ts';
import * as actions from './actions.ts';
import type { Item, Selection } from './selection.ts';

const words = (text: string) =>
  text
    .split(',')
    .map((w) => w.trim())
    .filter(Boolean);

/** What can be done to every item picked at once. */
export default function BulkBar({
  selection,
  shown,
  onDone,
  onChanged,
}: {
  selection: Selection;
  /** What the grid shows, for "all". */
  shown: Item[];
  onDone: () => void;
  onChanged: () => void;
}) {
  const { t } = useTranslation();
  const items = [...selection.chosen.values()];
  const none = items.length === 0;
  const series = items.filter((i) => !isBookItem(i));
  const editable = items.length > 0 && items.every((i) => canEdit(i.id));
  const [progress, setProgress] = React.useState<number | null>(null);
  const [open, setOpen] = React.useState<'list' | 'edit' | 'remove' | null>(
    null
  );

  const run = async (action: (item: Item) => Promise<unknown>) => {
    setOpen(null);
    setProgress(0);
    const { done, failed } = await actions.onEach(items, action, setProgress);
    setProgress(null);
    if (failed.length > 0) {
      ToasterHandler(
        `${t('bulk_failed', { count: failed.length })} ${failed[0].item.title}: ${failed[0].reason}`,
        'error'
      );
    } else {
      ToasterHandler(t('bulk_done', { count: done }), 'success');
      selection.clear();
    }
    onChanged();
  };

  const attempt = async (action: () => Promise<unknown>) => {
    setOpen(null);
    setProgress(0);
    try {
      await action();
      ToasterHandler(t('bulk_done', { count: items.length }), 'success');
      selection.clear();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setProgress(null);
      onChanged();
    }
  };

  const main = [
    {
      label: t('READ'),
      icon: Check,
      act: () => run((i) => actions.setStatus(i, 'read')),
    },
    {
      label: t('mkunread'),
      icon: Circle,
      act: () => run((i) => actions.setStatus(i, 'unread')),
    },
    {
      label: t('want_to_read'),
      icon: BookmarkPlus,
      act: () => attempt(() => actions.wantAll(items)),
    },
    { label: t('list_add_to'), icon: ListPlus, act: () => setOpen('list') },
  ];

  return (
    <div
      role="toolbar"
      aria-label={t('bulk_select')}
      className="fixed inset-x-3 bottom-[calc(env(safe-area-inset-bottom)+0.75rem)] z-50 mx-auto max-w-3xl space-y-2 rounded-2xl border bg-popover p-3 text-popover-foreground shadow-2xl"
    >
      <div className="flex items-center gap-2">
        <Button
          variant="ghost"
          size="icon"
          className="size-9"
          aria-label={t('close')}
          title={t('close')}
          onClick={onDone}
        >
          <X className="size-4" />
        </Button>
        <span className="mr-auto text-sm font-medium tabular-nums">
          {t('bulk_count', { count: items.length })}
        </span>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => (none ? selection.addAll(shown) : selection.clear())}
        >
          {t(none ? 'bulk_all' : 'bulk_none')}
        </Button>
      </div>
      {progress !== null ? (
        <Progress value={(progress * 100) / Math.max(1, items.length)} />
      ) : (
        <div className="flex gap-1">
          {main.map(({ label, icon: Icon, act }) => (
            <Button
              key={label}
              variant="ghost"
              disabled={none}
              onClick={act}
              className="h-auto min-w-0 flex-1 flex-col gap-1 px-1 py-2 text-[11px]"
            >
              <Icon className="size-5" />
              <span className="max-w-full truncate">{label}</span>
            </Button>
          ))}
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost"
                disabled={none}
                className="h-auto min-w-0 flex-1 flex-col gap-1 px-1 py-2 text-[11px]"
              >
                <MoreHorizontal className="size-5" />
                <span className="max-w-full truncate">{t('bulk_more')}</span>
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent side="top" align="end">
              <DropdownMenuItem
                onClick={() => run((i) => actions.setFavorite(i, true))}
              >
                <Heart className="mr-2 size-4" />
                {t('bulk_favorite')}
              </DropdownMenuItem>
              <DropdownMenuItem
                onClick={() => run((i) => actions.setFavorite(i, false))}
              >
                <HeartOff className="mr-2 size-4" />
                {t('bulk_unfavorite')}
              </DropdownMenuItem>
              {editable && (
                <>
                  <DropdownMenuSeparator />
                  {series.length > 0 && (
                    <DropdownMenuItem onClick={() => setOpen('edit')}>
                      <Tags className="mr-2 size-4" />
                      {t('bulk_edit')}
                    </DropdownMenuItem>
                  )}
                  <DropdownMenuItem
                    onClick={() => run(actions.refreshMetadata)}
                  >
                    <RefreshCw className="mr-2 size-4" />
                    {t('refreshMetadata')}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    onClick={() => run((i) => actions.setLock(i, true))}
                  >
                    <Lock className="mr-2 size-4" />
                    {t('bulk_lock')}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    onClick={() => run((i) => actions.setLock(i, false))}
                  >
                    <LockOpen className="mr-2 size-4" />
                    {t('bulk_unlock')}
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem
                    variant="destructive"
                    onClick={() => setOpen('remove')}
                  >
                    <Trash2 className="mr-2 size-4" />
                    {t('bulk_remove')}
                  </DropdownMenuItem>
                </>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      )}

      {open === 'list' && (
        <ChooseList
          items={items}
          onClose={() => setOpen(null)}
          onChoose={(list) => attempt(() => actions.addToList(list, items))}
        />
      )}
      {open === 'edit' && (
        <EditSeries
          count={series.length}
          onClose={() => setOpen(null)}
          onSave={(change) => run((i) => actions.editSeries(i, change))}
        />
      )}
      <AlertDialog
        open={open === 'remove'}
        onOpenChange={(o) => !o && setOpen(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {t('bulk_remove_title', { count: items.length })}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {t('bulk_remove_hint')}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => run(actions.remove)}>
              {t('bulk_remove')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

function ChooseList({
  items,
  onClose,
  onChoose,
}: {
  items: Item[];
  onClose: () => void;
  onChoose: (list: ListsAPI.BookList) => void;
}) {
  const { t } = useTranslation();
  const [lists, setLists] = React.useState<ListsAPI.BookList[]>([]);
  const [name, setName] = React.useState('');
  const servers = [...new Set(items.map((i) => serverOf(i.id)))];
  const key = servers.join();

  React.useEffect(() => {
    ListsAPI.getLists().then(
      (all) =>
        setLists(
          all.filter(
            (l) =>
              l.mine &&
              !l.filter &&
              !l.want &&
              key.split(',').includes(serverOf(l.id) ?? '')
          )
        ),
      (e) => ToasterHandler(String(e), 'error')
    );
  }, [key]);

  const create = async (event: React.FormEvent) => {
    event.preventDefault();
    try {
      onChoose(await ListsAPI.saveList({ name, ordered: true }, servers[0]));
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{t('list_add_to')}</DialogTitle>
          <DialogDescription>
            {t(servers.length > 1 ? 'bulk_list_libraries' : 'bulk_count', {
              count: items.length,
            })}
          </DialogDescription>
        </DialogHeader>
        <div className="max-h-64 space-y-1 overflow-y-auto empty:hidden">
          {lists.map((list) => (
            <Button
              key={list.id}
              variant="ghost"
              className="w-full justify-between"
              onClick={() => onChoose(list)}
            >
              <span className="truncate">{list.name}</span>
              <span className="text-xs text-muted-foreground tabular-nums">
                {list.entries.length}
              </span>
            </Button>
          ))}
        </div>
        <form onSubmit={create} className="flex gap-2 border-t pt-4">
          <Input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={t('list_new')}
            aria-label={t('list_new')}
            maxLength={200}
          />
          <Button type="submit" disabled={!name.trim()}>
            {t('add')}
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function EditSeries({
  count,
  onClose,
  onSave,
}: {
  count: number;
  onClose: () => void;
  onSave: (change: actions.SeriesChange) => void;
}) {
  const { t } = useTranslation();
  const id = React.useId();
  const [add, setAdd] = React.useState('');
  const [remove, setRemove] = React.useState('');
  const [status, setStatus] = React.useState('');
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{t('bulk_edit')}</DialogTitle>
          <DialogDescription>
            {t('bulk_edit_hint', { count })}
          </DialogDescription>
        </DialogHeader>
        <form
          className="space-y-4"
          onSubmit={(e) => {
            e.preventDefault();
            onSave({
              addGenres: words(add),
              removeGenres: words(remove),
              status,
            });
          }}
        >
          <div className="space-y-2">
            <Label htmlFor={`${id}-add`}>{t('bulk_add_genres')}</Label>
            <Input
              id={`${id}-add`}
              value={add}
              placeholder="Sci-Fi, Horror"
              onChange={(e) => setAdd(e.target.value)}
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor={`${id}-remove`}>{t('bulk_remove_genres')}</Label>
            <Input
              id={`${id}-remove`}
              value={remove}
              onChange={(e) => setRemove(e.target.value)}
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor={`${id}-status`}>{t('status')}</Label>
            <NativeSelect
              id={`${id}-status`}
              value={status}
              onChange={(e) => setStatus(e.target.value)}
            >
              <option value="">{t('bulk_keep')}</option>
              {['RELEASING', 'FINISHED', 'NOT_YET_RELEASED'].map((s) => (
                <option key={s} value={s}>
                  {t(s)}
                </option>
              ))}
            </NativeSelect>
          </div>
          <div className="flex justify-end gap-2">
            <Button type="button" variant="outline" onClick={onClose}>
              {t('cancel')}
            </Button>
            <Button type="submit" disabled={!add && !remove && !status}>
              {t('save')}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
