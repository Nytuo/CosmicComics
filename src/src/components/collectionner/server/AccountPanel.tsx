import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { openUrl } from '@tauri-apps/plugin-opener';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import type { ServerApi } from '@/API/CosmicAPI';
import { MIN_PASSWORD } from './SignInForm.tsx';

/** Lets the user sign in with the provider of the server. */
function ProviderLink({ api }: { api: ServerApi }) {
  const { t } = useTranslation();
  const [provider, setProvider] =
    React.useState<Awaited<ReturnType<ServerApi['provider']>>>(null);

  React.useEffect(() => {
    api.provider().then(setProvider, () => setProvider(null));
  }, [api]);

  if (!provider) return null;
  const { name } = provider;
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-md border p-3">
      <p className="text-sm">
        {t(provider.linked ? 'server_provider_linked' : 'server_provider_not', {
          name,
        })}
      </p>
      {!provider.linked && (
        <Button
          size="sm"
          variant="outline"
          onClick={() =>
            api
              .linkProvider()
              .then(openUrl)
              .catch((e) => ToasterHandler(String(e), 'error'))
          }
        >
          {t('server_provider_link')}
        </Button>
      )}
    </div>
  );
}

/** Lets any user change their own password. */
export default function AccountPanel({ api }: { api: ServerApi }) {
  const { t } = useTranslation();
  const [current, setCurrent] = React.useState('');
  const [next, setNext] = React.useState('');
  const [repeat, setRepeat] = React.useState('');
  const [busy, setBusy] = React.useState(false);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (next !== repeat) {
      ToasterHandler(t('server_passwords_differ'), 'error');
      return;
    }
    setBusy(true);
    try {
      await api.changePassword(current, next);
      setCurrent('');
      setNext('');
      setRepeat('');
      ToasterHandler(t('server_password_changed'), 'success');
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
    }
  }

  const fields = [
    ['current', 'server_password_current', current, setCurrent],
    ['new', 'server_password_new', next, setNext],
    ['repeat', 'server_password_repeat', repeat, setRepeat],
  ] as const;

  return (
    <form onSubmit={submit} className="space-y-4">
      <ProviderLink api={api} />
      <p className="text-sm text-muted-foreground">
        {t('server_password_change_hint')}
      </p>
      {fields.map(([id, label, value, set]) => (
        <div key={id} className="space-y-2">
          <Label htmlFor={`srv-pw-${id}`}>{t(label)}</Label>
          <Input
            id={`srv-pw-${id}`}
            type="password"
            value={value}
            onChange={(e) => set(e.target.value)}
            autoComplete={
              id === 'current' ? 'current-password' : 'new-password'
            }
            minLength={id === 'new' ? MIN_PASSWORD : undefined}
            required
          />
        </div>
      ))}
      <div className="flex justify-end">
        <Button type="submit" disabled={busy}>
          {t('server_password_change')}
        </Button>
      </div>
    </form>
  );
}
