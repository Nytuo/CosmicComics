import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Spinner } from '@/components/ui/spinner.tsx';

export const MIN_PASSWORD = 8;

export interface Credentials {
  username: string;
  password: string;
  setupCode?: string;
}

/**
 * Sign-in form of a server, or creation of its first administrator when it was
 * just installed. Shared by the app and the browser client.
 */
export default function SignInForm({
  setup,
  onSubmit,
  secondary,
  provider,
  onProvider,
}: {
  setup: boolean;
  onSubmit: (credentials: Credentials) => Promise<void>;
  secondary?: React.ReactNode;
  /** Name of the service that also signs in. */
  provider?: string | null;
  onProvider?: () => Promise<void>;
}) {
  const { t } = useTranslation();
  const [setupCode, setSetupCode] = React.useState('');
  const [username, setUsername] = React.useState('');
  const [password, setPassword] = React.useState('');
  const [repeat, setRepeat] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (setup && password !== repeat) {
      setError(t('server_passwords_differ'));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onSubmit({
        username,
        password,
        setupCode: setup ? setupCode : undefined,
      });
    } catch (e) {
      setError(
        String(e) === 'unauthorized' ? t('server_wrong_password') : String(e)
      );
    } finally {
      setBusy(false);
    }
  }

  async function withProvider() {
    setBusy(true);
    setError(null);
    try {
      await onProvider?.();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} className="space-y-4">
      {setup && (
        <div className="space-y-2">
          <Label htmlFor="srv-code">{t('server_setup_code')}</Label>
          <Input
            id="srv-code"
            value={setupCode}
            onChange={(e) => setSetupCode(e.target.value)}
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            required
          />
          <p className="text-xs text-muted-foreground">
            {t('server_setup_code_hint')}
          </p>
        </div>
      )}
      <div className="space-y-2">
        <Label htmlFor="srv-user">{t('server_username')}</Label>
        <Input
          id="srv-user"
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          autoCapitalize="none"
          autoCorrect="off"
          autoComplete="username"
          required
        />
      </div>
      <div className="space-y-2">
        <Label htmlFor="srv-pass">{t('server_password')}</Label>
        <Input
          id="srv-pass"
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoComplete={setup ? 'new-password' : 'current-password'}
          minLength={setup ? MIN_PASSWORD : undefined}
          required
        />
      </div>
      {setup && (
        <div className="space-y-2">
          <Label htmlFor="srv-repeat">{t('server_password_repeat')}</Label>
          <Input
            id="srv-repeat"
            type="password"
            value={repeat}
            onChange={(e) => setRepeat(e.target.value)}
            autoComplete="new-password"
            required
          />
        </div>
      )}
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        {secondary}
        <Button type="submit" disabled={busy}>
          {busy && <Spinner className="mr-2" />}
          {setup ? t('server_create_admin') : t('server_sign_in')}
        </Button>
      </div>
      {provider && !setup && (
        <Button
          type="button"
          variant="outline"
          className="w-full"
          disabled={busy}
          onClick={withProvider}
        >
          {t('server_sign_in_with', { name: provider })}
        </Button>
      )}
    </form>
  );
}
