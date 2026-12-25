import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Server, ShieldAlert } from 'lucide-react';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import { Button } from '@/components/ui/button.tsx';
import { Checkbox } from '@/components/ui/checkbox.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';
import * as CosmicAPI from '@/API/CosmicAPI';
import SignInForm, { type Credentials } from './SignInForm.tsx';

interface Props {
  open: boolean;
  onClose: () => void;
  onSignedIn: (server: CosmicAPI.CosmicServerInfo) => void;
  prefillUrl?: string;
}

/** Links the app to a server: find it first, then sign in to what was found. */
export default function CosmicServerDialog({
  open,
  onClose,
  onSignedIn,
  prefillUrl,
}: Props) {
  const { t } = useTranslation();
  const [url, setUrl] = React.useState('');
  const [insecure, setInsecure] = React.useState(false);
  const [found, setFound] = React.useState<CosmicAPI.FoundServer | null>(null);
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);

  const [code, setCode] = React.useState<string | null>(null);
  const waiting = React.useRef<AbortController | null>(null);

  React.useEffect(() => {
    if (!open) return;
    setUrl(prefillUrl ?? '');
    setFound(null);
    setError(null);
    return () => waiting.current?.abort();
  }, [open, prefillUrl]);

  async function signInWithProvider() {
    if (!found) return;
    waiting.current?.abort();
    const controller = new AbortController();
    waiting.current = controller;
    try {
      const server = await CosmicAPI.loginWithProvider(
        found.url,
        insecure,
        setCode,
        controller.signal
      );
      if (server) onSignedIn(server);
    } finally {
      setCode(null);
    }
  }

  async function find(event: React.FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      setFound(await CosmicAPI.findServer(url, insecure));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function signIn(credentials: Credentials) {
    if (!found) return;
    onSignedIn(
      await CosmicAPI.login({
        ...credentials,
        url: found.url,
        allowInsecure: insecure,
      })
    );
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="w-[95vw] max-h-[90svh] overflow-y-auto sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{t('server_add')}</DialogTitle>
          <DialogDescription>
            {found?.setup_required
              ? t('server_setup_desc')
              : t('server_add_desc')}
          </DialogDescription>
        </DialogHeader>

        {found ? (
          <div className="space-y-4">
            <div className="space-y-2 rounded-md border p-3 text-sm">
              <p className="flex items-center gap-2 font-medium">
                <Server className="h-4 w-4 shrink-0" />
                {found.name}
              </p>
              <p className="truncate text-muted-foreground">
                {found.url} · v{found.version}
              </p>
              {found.url.startsWith('http://') && (
                <p className="flex items-start gap-2 text-xs text-muted-foreground">
                  <ShieldAlert className="h-3.5 w-3.5 mt-0.5 shrink-0" />
                  {t('server_not_encrypted')}
                </p>
              )}
            </div>
            {code && (
              <div role="status" className="rounded-md border p-3 text-center">
                <p className="text-sm">{t('server_provider_wait')}</p>
                <p className="font-mono text-2xl tracking-widest">
                  {code.slice(0, 3)} {code.slice(3)}
                </p>
              </div>
            )}
            <SignInForm
              setup={found.setup_required}
              onSubmit={signIn}
              provider={found.oidc}
              onProvider={signInWithProvider}
              secondary={
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => setFound(null)}
                >
                  {t('back')}
                </Button>
              }
            />
          </div>
        ) : (
          <form onSubmit={find} className="space-y-4">
            <div className="space-y-2">
              <Label htmlFor="srv-url">{t('server_address')}</Label>
              <Input
                id="srv-url"
                value={url}
                onChange={(e) => setUrl(e.target.value)}
                placeholder="192.168.1.10:5577"
                autoCapitalize="none"
                autoCorrect="off"
                inputMode="url"
                required
              />
            </div>
            <div className="flex items-center gap-2">
              <Checkbox
                id="srv-insecure"
                checked={insecure}
                onCheckedChange={(v) => setInsecure(v === true)}
              />
              <Label htmlFor="srv-insecure" className="text-sm font-normal">
                {t('jellyfin_allow_insecure')}
              </Label>
            </div>
            {error && (
              <p role="alert" className="text-sm text-destructive">
                {error}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button type="button" variant="outline" onClick={onClose}>
                {t('cancel')}
              </Button>
              <Button type="submit" disabled={busy || !url.trim()}>
                {busy && <Spinner className="mr-2" />}
                {t('server_continue')}
              </Button>
            </div>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
