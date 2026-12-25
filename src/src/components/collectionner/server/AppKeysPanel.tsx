import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Copy, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import type { AppKey, ServerApi } from '@/API/CosmicAPI';

/** Passwords for other apps and e-readers, and where to type them. */
export default function AppKeysPanel({
  api,
  url,
}: {
  api: ServerApi;
  /** Address of the server. */
  url: string;
}) {
  const { t, i18n } = useTranslation();
  const [keys, setKeys] = React.useState<AppKey[]>([]);
  const [name, setName] = React.useState('');
  const [secret, setSecret] = React.useState<string | null>(null);
  const [busy, setBusy] = React.useState(false);

  const refresh = React.useCallback(() => api.appKeys().then(setKeys), [api]);
  React.useEffect(() => {
    refresh().catch((e) => ToasterHandler(String(e), 'error'));
  }, [refresh]);

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
      await refresh();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const create = (event: React.FormEvent) => {
    event.preventDefault();
    run(async () => {
      setSecret((await api.createAppKey(name)).secret);
      setName('');
    });
  };

  const copy = (text: string) =>
    navigator.clipboard.writeText(text).then(
      () => ToasterHandler(t('server_copied'), 'success'),
      (e) => ToasterHandler(String(e), 'error')
    );

  const day = (date: string) =>
    new Date(date).toLocaleDateString(i18n.language);

  const base = url.replace(/\/$/, '');
  const addresses = [
    [t('appkeys_opds'), `${base}/opds/v1`],
    [t('appkeys_koreader'), `${base}/koreader`],
    [
      t('appkeys_kobo'),
      `api_endpoint=${base}/kobo/${secret ?? t('appkeys_your_key')}`,
    ],
  ];

  return (
    <section className="space-y-4">
      <p className="text-sm text-muted-foreground">{t('appkeys_hint')}</p>
      <form onSubmit={create} className="flex gap-2">
        <Input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={t('appkeys_name')}
          aria-label={t('appkeys_name')}
          maxLength={64}
        />
        <Button type="submit" disabled={busy || !name.trim()}>
          {t('appkeys_create')}
        </Button>
      </form>
      {secret && (
        <div className="space-y-2 rounded-md border border-secondary p-3">
          <p className="text-sm">{t('appkeys_once')}</p>
          <div className="flex items-center gap-2">
            <code className="min-w-0 flex-1 font-mono text-base break-all select-all">
              {secret}
            </code>
            <Button
              size="icon"
              variant="outline"
              aria-label={t('server_copy')}
              onClick={() => copy(secret)}
            >
              <Copy className="h-4 w-4" />
            </Button>
          </div>
        </div>
      )}
      <ul className="divide-y rounded-md border empty:hidden">
        {keys.map((key) => (
          <li key={key.id} className="flex items-center gap-3 p-3">
            <span className="min-w-0 flex-1">
              <span className="block truncate text-sm font-medium">
                {key.name}
              </span>
              <span className="block text-xs text-muted-foreground">
                {key.used_at
                  ? t('appkeys_used', { date: day(key.used_at) })
                  : t('appkeys_unused')}
              </span>
            </span>
            <Button
              size="icon"
              variant="ghost"
              disabled={busy}
              title={t('DELETE')}
              aria-label={`${t('DELETE')} ${key.name}`}
              onClick={() => run(() => api.deleteAppKey(key.id))}
            >
              <Trash2 className="h-4 w-4" />
            </Button>
          </li>
        ))}
      </ul>
      <dl className="space-y-3 text-sm">
        {addresses.map(([label, value]) => (
          <div key={label}>
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="flex items-center gap-2">
              <code className="min-w-0 flex-1 break-all">{value}</code>
              <Button
                size="icon"
                variant="ghost"
                className="size-8"
                aria-label={`${t('server_copy')}: ${label}`}
                onClick={() => copy(value)}
              >
                <Copy className="h-4 w-4" />
              </Button>
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
