import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { open } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import { Cloud, FolderOpen } from 'lucide-react';
import { Button } from '@/components/ui/button.tsx';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as OpdsAPI from '@/API/OpdsAPI';
import type { CloudKind, PlaceKind, SignIn } from '@/API/OpdsAPI';

const CLOUDS: Record<
  CloudKind,
  { name: string; settings: string; builtIn?: string }
> = {
  dropbox: {
    name: 'Dropbox',
    settings: 'https://www.dropbox.com/developers/apps',
    builtIn: import.meta.env.VITE_DROPBOX_CLIENT_ID,
  },
  onedrive: {
    name: 'OneDrive',
    settings: 'https://entra.microsoft.com',
    builtIn: import.meta.env.VITE_ONEDRIVE_CLIENT_ID,
  },
};

interface FormProps {
  onAdded: () => void;
}

const fail = (e: unknown) => ToasterHandler(String(e), 'error');

/** Adds a server, a shared folder or a cloud to read from. */
export default function AddPlace({
  kind,
  onClose,
  onAdded,
}: FormProps & { kind: PlaceKind; onClose: () => void }) {
  const { t } = useTranslation();
  const title =
    kind === 'dropbox' || kind === 'onedrive'
      ? CLOUDS[kind].name
      : t(`remote_${kind}`);

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-h-[90svh] overflow-y-auto sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription className="sr-only">
            {t('opds_desc')}
          </DialogDescription>
        </DialogHeader>
        {(kind === 'opds' || kind === 'smb') && (
          <Address kind={kind} onAdded={onAdded} />
        )}
        {kind === 'folder' && <LocalFolder onAdded={onAdded} />}
        {(kind === 'dropbox' || kind === 'onedrive') && (
          <CloudSignIn kind={kind} onAdded={onAdded} />
        )}
      </DialogContent>
    </Dialog>
  );
}

function Address({ kind, onAdded }: FormProps & { kind: 'opds' | 'smb' }) {
  const { t } = useTranslation();
  const id = React.useId();
  const [url, setUrl] = React.useState('');
  const [username, setUsername] = React.useState('');
  const [password, setPassword] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const opds = kind === 'opds';

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    setBusy(true);
    try {
      if (opds) await OpdsAPI.addCatalog(url, username, password);
      else await OpdsAPI.addPlace(kind, url, username, password);
      onAdded();
    } catch (e) {
      fail(e);
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} className="space-y-4">
      <p className="text-sm text-muted-foreground">
        {t(opds ? 'opds_add_hint' : 'remote_smb_hint')}
      </p>
      <div className="space-y-2">
        <Label htmlFor={`${id}-url`}>
          {t(opds ? 'opds_address' : 'remote_address')}
        </Label>
        <Input
          id={`${id}-url`}
          inputMode="url"
          autoCapitalize="none"
          autoCorrect="off"
          placeholder={
            opds
              ? 'https://komga.example.org/opds/v1.2/catalog'
              : 'smb://192.168.1.10/Comics'
          }
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          required
        />
      </div>
      <div className="space-y-2">
        <Label htmlFor={`${id}-user`}>{t('opds_user')}</Label>
        <Input
          id={`${id}-user`}
          autoCapitalize="none"
          autoComplete="off"
          value={username}
          onChange={(e) => setUsername(e.target.value)}
        />
      </div>
      <div className="space-y-2">
        <Label htmlFor={`${id}-password`}>{t('opds_password')}</Label>
        <Input
          id={`${id}-password`}
          type="password"
          autoComplete="off"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
        />
      </div>
      <div className="flex justify-end">
        <Button type="submit" disabled={busy}>
          {busy && <Spinner />}
          {t('add')}
        </Button>
      </div>
    </form>
  );
}

function LocalFolder({ onAdded }: FormProps) {
  const { t } = useTranslation();
  const [icloud, setIcloud] = React.useState<string | null>(null);

  React.useEffect(() => {
    OpdsAPI.icloudFolder().then(setIcloud, () => {});
  }, []);

  const add = async (path: string | null) => {
    if (!path) return;
    await OpdsAPI.addPlace('folder', path, '', '').then(onAdded, fail);
  };

  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">{t('remote_folder_hint')}</p>
      <div className="flex flex-wrap gap-2">
        {icloud && (
          <Button onClick={() => add(icloud)}>
            <Cloud className="size-4" />
            {t('remote_use_icloud')}
          </Button>
        )}
        <Button
          variant="outline"
          onClick={() => open({ directory: true }).then(add, fail)}
        >
          <FolderOpen className="size-4" />
          {t('remote_choose')}
        </Button>
      </div>
    </div>
  );
}

function CloudSignIn({ kind, onAdded }: FormProps & { kind: CloudKind }) {
  const { t } = useTranslation();
  const id = React.useId();
  const { name, settings, builtIn } = CLOUDS[kind];
  const key = `${kind}ClientId`;
  const [client, setClient] = React.useState(
    () => builtIn || (localStorage.getItem(key) ?? '')
  );
  const [signIn, setSignIn] = React.useState<SignIn | null>(null);
  const [code, setCode] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const here = React.useRef(true);
  React.useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);

  const connect = async (secret: string, pasted: string) => {
    setBusy(true);
    try {
      await OpdsAPI.connectCloud(kind, client, secret, pasted);
      onAdded();
    } catch (e) {
      // Someone who left does not care that the code has ended.
      if (!here.current) return;
      fail(e);
      setBusy(false);
      if (kind === 'onedrive') setSignIn(null);
    }
  };

  const begin = async () => {
    if (!builtIn) localStorage.setItem(key, client.trim());
    try {
      const next = await OpdsAPI.beginCloud(kind, client);
      setSignIn(next);
      await openUrl(next.page);
      // OneDrive tells by itself when the code was typed.
      if (next.code) await connect(next.secret, '');
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="space-y-4">
      {!builtIn && (
        <div className="space-y-2">
          <Label htmlFor={`${id}-client`}>{t('remote_client', { name })}</Label>
          <Input
            id={`${id}-client`}
            autoCapitalize="none"
            value={client}
            onChange={(e) => setClient(e.target.value)}
          />
          <p className="text-xs break-words text-muted-foreground">
            {t('remote_client_hint')}{' '}
            <button
              type="button"
              className="underline"
              onClick={() => openUrl(settings).catch(fail)}
            >
              {settings}
            </button>
          </p>
        </div>
      )}
      <Button
        variant={signIn ? 'outline' : 'default'}
        disabled={!client.trim() || busy}
        onClick={begin}
      >
        {t('remote_allow', { name })}
      </Button>
      {signIn?.code && (
        <div role="status" className="space-y-2 rounded-xl border p-4">
          <p className="text-center font-mono text-2xl tracking-widest select-all">
            {signIn.code}
          </p>
          <p className="text-sm text-muted-foreground">
            {t('remote_type_code')}
          </p>
        </div>
      )}
      {signIn && !signIn.code && (
        <form
          className="space-y-2"
          onSubmit={(event) => {
            event.preventDefault();
            connect(signIn.secret, code);
          }}
        >
          <Label htmlFor={`${id}-code`}>{t('remote_code', { name })}</Label>
          <div className="flex gap-2">
            <Input
              id={`${id}-code`}
              autoCapitalize="none"
              autoComplete="off"
              value={code}
              onChange={(e) => setCode(e.target.value)}
              required
            />
            <Button type="submit" disabled={busy}>
              {t('add')}
            </Button>
          </div>
        </form>
      )}
    </div>
  );
}
