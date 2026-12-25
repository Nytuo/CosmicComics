import * as React from 'react';
import { useTranslation } from 'react-i18next';
import type { ServerUser } from '@/API/CosmicAPI';
import SignInForm, {
  type Credentials,
} from '@/components/collectionner/server/SignInForm.tsx';
import { client, loadClient } from './client';
import { SIGNED_OUT } from './tauri/core';

/** The browser client's version of `lib/platform.tsx`. */

export const IS_WEB = true;

interface PublicInfo {
  name: string;
  setup_required: boolean;
  oidc: string | null;
}

let user: ServerUser | null = null;
let info: PublicInfo | null = null;
let failure: string | null = null;

export const webUser = () => user;
export const webServerName = () => info?.name ?? '';

export async function prepare(): Promise<void> {
  try {
    const loaded = await loadClient();
    info = (await loaded.info()) as PublicInfo;
    if (!info.setup_required) {
      user = (await loaded.me().catch((e) => {
        if (e === 'unauthorized') return null;
        throw e;
      })) as ServerUser | null;
    }
  } catch (e) {
    failure = String(e);
  }
}

export async function signOut(): Promise<void> {
  await client().logout();
  // Someone else may sit down at this browser next.
  for (const key of Object.keys(localStorage)) {
    if (/^(currentBook|currentPage|currentFraction|epub\.cfi:)/.test(key)) {
      localStorage.removeItem(key);
    }
  }
  sessionStorage.clear();
  window.location.assign('/');
}

export function Gate({ children }: { children: React.ReactNode }) {
  const { t } = useTranslation();
  const [signedIn, setSignedIn] = React.useState(user !== null);

  React.useEffect(() => {
    const onSignedOut = () => {
      user = null;
      setSignedIn(false);
    };
    window.addEventListener(SIGNED_OUT, onSignedOut);
    return () => window.removeEventListener(SIGNED_OUT, onSignedOut);
  }, []);

  if (signedIn) return children;

  const setup = info?.setup_required ?? false;
  const submit = async ({ username, password, setupCode }: Credentials) => {
    user = (
      setup
        ? await client().setup(setupCode ?? '', username, password)
        : await client().login(username, password)
    ) as ServerUser;
    if (info) info = { ...info, setup_required: false };
    setSignedIn(true);
  };

  return (
    <main className="flex min-h-svh items-center justify-center bg-background p-4 text-foreground">
      <div className="w-full max-w-sm space-y-6 rounded-xl border bg-card p-6 shadow-lg">
        <div className="flex flex-col items-center gap-3 text-center">
          <img src="/Images/Logo.png" alt="" className="size-20" />
          <h1 className="text-xl font-semibold">
            {info?.name ?? 'Cosmic Comics'}
          </h1>
          {setup && (
            <p className="text-sm text-muted-foreground">
              {t('server_setup_desc')}
            </p>
          )}
        </div>
        {failure ? (
          <p role="alert" className="text-center text-sm text-destructive">
            {failure}
          </p>
        ) : (
          <SignInForm
            setup={setup}
            onSubmit={submit}
            provider={info?.oidc}
            onProvider={async () =>
              window.location.assign(await client().oidcAddress())
            }
          />
        )}
      </div>
    </main>
  );
}
