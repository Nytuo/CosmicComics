import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Pencil, Plus, Trash2 } from 'lucide-react';
import { Badge } from '@/components/ui/badge.tsx';
import { Button } from '@/components/ui/button.tsx';
import { Checkbox } from '@/components/ui/checkbox.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import type {
  ServerApi,
  ServerLibrary,
  ServerUser,
  UserForm,
} from '@/API/CosmicAPI';
import { MIN_PASSWORD } from './SignInForm.tsx';

/** `scan_path:abc@server` → `abc`, the form access lists use. */
const libraryKey = (id: string) => id.replace(/^\w+:/, '').replace(/@\w+$/, '');

const NEW_USER: UserForm = {
  name: '',
  password: '',
  role: 'user',
  can_edit: false,
  libraries: null,
};

export default function UsersPanel({
  api,
  self,
}: {
  api: ServerApi;
  self: ServerUser;
}) {
  const { t } = useTranslation();
  const [users, setUsers] = React.useState<ServerUser[]>([]);
  const [libraries, setLibraries] = React.useState<ServerLibrary[]>([]);
  const [form, setForm] = React.useState<(UserForm & { id?: string }) | null>(
    null
  );
  const [removing, setRemoving] = React.useState<string | null>(null);
  const [busy, setBusy] = React.useState(false);

  const refresh = React.useCallback(async () => {
    try {
      const [list, shelves] = await Promise.all([api.users(), api.libraries()]);
      setUsers(list);
      setLibraries(shelves);
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  }, [api]);

  React.useEffect(() => {
    refresh();
  }, [refresh]);

  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    try {
      await action();
      await refresh();
      return true;
    } catch (e) {
      ToasterHandler(String(e), 'error');
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function save(event: React.FormEvent) {
    event.preventDefault();
    if (!form) return;
    const { id, password, ...rest } = form;
    const user = { ...rest, ...(password ? { password } : {}) };
    const saved = await run(() =>
      id ? api.updateUser(id, user) : api.createUser(user)
    );
    if (saved) setForm(null);
  }

  const toggleLibrary = (key: string, on: boolean) =>
    setForm(
      (f) =>
        f && {
          ...f,
          libraries: on
            ? [...(f.libraries ?? []), key]
            : (f.libraries ?? []).filter((l) => l !== key),
        }
    );

  return (
    <div className="space-y-4">
      <div className="flex justify-end">
        <Button size="sm" onClick={() => setForm(NEW_USER)}>
          <Plus className="h-4 w-4 mr-2" />
          {t('server_add_user')}
        </Button>
      </div>

      {form && (
        <form onSubmit={save} className="space-y-4 rounded-md border p-4">
          <div className="space-y-2">
            <Label htmlFor="srv-u-name">{t('server_username')}</Label>
            <Input
              id="srv-u-name"
              value={form.name}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
              autoCapitalize="none"
              autoComplete="off"
              required
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="srv-u-pass">{t('server_password')}</Label>
            <Input
              id="srv-u-pass"
              type="password"
              value={form.password ?? ''}
              onChange={(e) => setForm({ ...form, password: e.target.value })}
              autoComplete="new-password"
              minLength={MIN_PASSWORD}
              required={!form.id}
            />
            {form.id && (
              <p className="text-xs text-muted-foreground">
                {t('server_password_keep')}
              </p>
            )}
          </div>
          <div className="flex items-center justify-between gap-4">
            <div>
              <Label htmlFor="srv-u-admin">{t('server_role_admin')}</Label>
              <p className="text-xs text-muted-foreground">
                {t('server_role_admin_hint')}
              </p>
            </div>
            <Switch
              id="srv-u-admin"
              checked={form.role === 'admin'}
              onCheckedChange={(on) =>
                setForm({ ...form, role: on ? 'admin' : 'user' })
              }
            />
          </div>
          {form.role !== 'admin' && (
            <>
              <div className="flex items-center justify-between gap-4">
                <div>
                  <Label htmlFor="srv-u-edit">{t('server_can_edit')}</Label>
                  <p className="text-xs text-muted-foreground">
                    {t('server_can_edit_hint')}
                  </p>
                </div>
                <Switch
                  id="srv-u-edit"
                  checked={form.can_edit}
                  onCheckedChange={(can_edit) => setForm({ ...form, can_edit })}
                />
              </div>
              <div className="flex items-center justify-between gap-4">
                <Label htmlFor="srv-u-all">{t('server_all_libraries')}</Label>
                <Switch
                  id="srv-u-all"
                  checked={form.libraries === null}
                  onCheckedChange={(all) =>
                    setForm({ ...form, libraries: all ? null : [] })
                  }
                />
              </div>
              {form.libraries && (
                <div className="space-y-2 pl-1">
                  {libraries.map((library) => {
                    const key = libraryKey(library.id);
                    return (
                      <div key={key} className="flex items-center gap-2">
                        <Checkbox
                          id={`srv-u-lib-${key}`}
                          checked={form.libraries?.includes(key)}
                          onCheckedChange={(on) =>
                            toggleLibrary(key, on === true)
                          }
                        />
                        <Label
                          htmlFor={`srv-u-lib-${key}`}
                          className="font-normal"
                        >
                          {library.name}
                        </Label>
                      </div>
                    );
                  })}
                </div>
              )}
            </>
          )}
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              onClick={() => setForm(null)}
            >
              {t('cancel')}
            </Button>
            <Button type="submit" disabled={busy}>
              {form.id ? t('save') : t('add')}
            </Button>
          </div>
        </form>
      )}

      <ul className="divide-y rounded-md border">
        {users.map((user) => (
          <li key={user.id} className="space-y-2 p-3">
            <div className="flex items-center gap-2">
              <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
                <span className="truncate text-sm font-medium">
                  {user.name}
                </span>
                {user.role === 'admin' ? (
                  <Badge variant="secondary">{t('server_role_admin')}</Badge>
                ) : (
                  user.can_edit && (
                    <Badge variant="outline">{t('server_can_edit')}</Badge>
                  )
                )}
              </div>
              <Button
                variant="ghost"
                size="icon"
                className="h-8 w-8"
                title={t('EDIT')}
                aria-label={`${t('EDIT')} ${user.name}`}
                onClick={() =>
                  setForm({
                    id: user.id,
                    name: user.name,
                    role: user.role,
                    can_edit: user.can_edit,
                    libraries: user.libraries,
                  })
                }
              >
                <Pencil className="h-4 w-4" />
              </Button>
              {user.id !== self.id && (
                <Button
                  variant="ghost"
                  size="icon"
                  className="h-8 w-8 text-destructive hover:text-destructive"
                  title={t('DELETE')}
                  aria-label={`${t('DELETE')} ${user.name}`}
                  onClick={() => setRemoving(user.id)}
                >
                  <Trash2 className="h-4 w-4" />
                </Button>
              )}
            </div>
            {removing === user.id && (
              <div className="flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2 text-sm">
                <span className="flex-1">{t('server_user_remove')}</span>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => setRemoving(null)}
                >
                  {t('cancel')}
                </Button>
                <Button
                  size="sm"
                  variant="destructive"
                  disabled={busy}
                  onClick={async () => {
                    await run(() => api.deleteUser(user.id));
                    setRemoving(null);
                  }}
                >
                  {t('DELETE')}
                </Button>
              </div>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}
