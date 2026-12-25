import type { ReactNode } from 'react';
import type { ServerUser } from '@/API/CosmicAPI';

/**
 * What differs between the app and the browser client.
 *
 * This is the app's version. `vite --mode web` replaces this module by
 * `lib/web/platform.tsx`, and the `@tauri-apps` packages by `lib/web/tauri/*`.
 */

/** True when the page is served by a Cosmic Comics server. */
export const IS_WEB: boolean = false;

/** The user signed in to the browser client. */
export const webUser = (): ServerUser | null => null;

/** Name of the server the browser client was loaded from. */
export const webServerName = (): string => '';

export async function signOut(): Promise<void> {}

/** Runs before the first render. */
export async function prepare(): Promise<void> {}

/** Holds the screens back until they may be shown. */
export function Gate({ children }: { children: ReactNode }) {
  return children;
}
