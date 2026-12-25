import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { CheckCircle2, ChevronDown, TriangleAlert } from 'lucide-react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import {
  SERVICES,
  type ServiceInfo,
  type TrackerAccount,
  type TrackerApi,
} from '@/API/TrackerAPI';

const visit = (address: string) =>
  openUrl(address).catch((e) => ToasterHandler(String(e), 'error'));

/** The services that follow what a reader reads. */
export default function TrackerPanel({ api }: { api: TrackerApi }) {
  const { t } = useTranslation();
  const [accounts, setAccounts] = React.useState<TrackerAccount[]>();
  const [busy, setBusy] = React.useState(false);

  React.useEffect(() => {
    api.status().then(
      (all) => setAccounts(all ?? []),
      () => setAccounts([])
    );
  }, [api]);

  async function run(work: () => Promise<void>) {
    setBusy(true);
    try {
      await work();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
    }
  }

  if (!accounts) return null;
  const others = (service: string) =>
    accounts.filter((a) => a.service !== service);
  return (
    <section className="space-y-4">
      <p className="text-sm text-muted-foreground">{t('tracker_hint')}</p>
      <ul className="divide-y rounded-xl border">
        {SERVICES.map((service) => {
          const account = accounts.find((a) => a.service === service.id);
          return (
            <li key={service.id}>
              <details className="group" name="tracker">
                <summary className="flex cursor-pointer list-none items-center gap-2 p-4 text-sm font-medium [&::-webkit-details-marker]:hidden">
                  {service.name}
                  <span className="ml-auto flex items-center gap-1.5 text-xs font-normal text-muted-foreground">
                    {account && !account.error && (
                      <CheckCircle2 className="size-4 text-green-500" />
                    )}
                    {account?.error && (
                      <TriangleAlert className="size-4 text-destructive" />
                    )}
                    {account?.name}
                    <ChevronDown className="size-4 transition-transform group-open:rotate-180" />
                  </span>
                </summary>
                <div className="space-y-4 px-4 pb-4">
                  {account?.error && (
                    <p role="alert" className="text-sm text-destructive">
                      {t('tracker_expired', { service: service.name })}
                    </p>
                  )}
                  {account && (
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={busy}
                      onClick={() =>
                        run(async () => {
                          await api.disconnect(service.id);
                          setAccounts(others(service.id));
                        })
                      }
                    >
                      {t('tracker_disconnect')}
                    </Button>
                  )}
                  {(!account || account.error) && (
                    <SignIn
                      service={service}
                      api={api}
                      busy={busy}
                      onConnect={(name, secret) =>
                        run(async () => {
                          const done = await api.connect(
                            service.id,
                            name,
                            secret
                          );
                          setAccounts([...others(service.id), done]);
                        })
                      }
                    />
                  )}
                </div>
              </details>
            </li>
          );
        })}
      </ul>
      {accounts.some((a) => !a.error) && (
        <Button
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() =>
            run(async () => {
              const count = await api.sendEverything();
              ToasterHandler(t('tracker_sending', { count }), 'success');
            })
          }
        >
          {t('tracker_send_all')}
        </Button>
      )}
    </section>
  );
}

function SignIn({
  service,
  api,
  busy,
  onConnect,
}: {
  service: ServiceInfo;
  api: TrackerApi;
  busy: boolean;
  onConnect: (name: string, secret: string) => void;
}) {
  const { t } = useTranslation();
  const id = React.useId();
  // The first service had this name for its own.
  const key =
    service.id === 'anilist' ? 'anilistClientId' : `${service.id}ClientId`;
  const [client, setClient] = React.useState(
    () => service.builtIn || (localStorage.getItem(key) ?? '')
  );
  const [name, setName] = React.useState('');
  const [secret, setSecret] = React.useState('');
  const password = service.signIn === 'password';

  const openPage = async () => {
    if (!service.builtIn) localStorage.setItem(key, client.trim());
    try {
      await openUrl(await api.begin(service.id, client.trim()));
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  };

  const label = password
    ? t('tracker_password')
    : service.id === 'myanimelist'
      ? t('tracker_address')
      : t('tracker_token', { service: service.name });

  return (
    <form
      className="space-y-4"
      onSubmit={(event) => {
        event.preventDefault();
        onConnect(name, secret);
        setSecret('');
      }}
    >
      {service.signIn === 'client' && !service.builtIn && (
        <div className="space-y-2">
          <Label htmlFor={`${id}-client`}>
            {t('tracker_client', { service: service.name })}
          </Label>
          <Input
            id={`${id}-client`}
            value={client}
            onChange={(e) => setClient(e.target.value)}
          />
          <p className="text-xs break-words text-muted-foreground">
            {t('tracker_client_hint', { address: service.back })}{' '}
            <button
              type="button"
              className="underline"
              onClick={() => visit(service.settings)}
            >
              {service.settings}
            </button>
          </p>
        </div>
      )}
      {service.signIn === 'client' && (
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={!client.trim()}
          onClick={openPage}
        >
          {t('tracker_open', { service: service.name })}
        </Button>
      )}
      {service.signIn === 'token' && (
        <p className="text-xs text-muted-foreground">
          {t('tracker_make_token')}{' '}
          <button
            type="button"
            className="underline"
            onClick={() => visit(service.settings)}
          >
            {service.settings}
          </button>
        </p>
      )}
      {password && (
        <div className="space-y-2">
          <Label htmlFor={`${id}-name`}>
            {t(service.id === 'kitsu' ? 'tracker_email' : 'tracker_username')}
          </Label>
          <Input
            id={`${id}-name`}
            autoComplete="off"
            value={name}
            onChange={(e) => setName(e.target.value)}
            required
          />
        </div>
      )}
      <div className="space-y-2">
        <Label htmlFor={`${id}-secret`}>{label}</Label>
        <Input
          id={`${id}-secret`}
          type="password"
          autoComplete="off"
          value={secret}
          onChange={(e) => setSecret(e.target.value)}
          required
        />
        {password && (
          <p className="text-xs text-muted-foreground">
            {t('tracker_password_hint', { service: service.name })}
          </p>
        )}
      </div>
      <Button type="submit" size="sm" disabled={busy || !secret.trim()}>
        {t('tracker_connect')}
      </Button>
    </form>
  );
}
