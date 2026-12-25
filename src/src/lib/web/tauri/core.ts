import { client } from '../client';

/** Replaces `@tauri-apps/api/core` in the browser client. */

export type InvokeArgs = Record<string, unknown>;
export interface InvokeOptions {
  headers: HeadersInit;
}

export const SIGNED_OUT = 'cosmic-signed-out';

const none = () => null;
const no = () => false;
const empty = () => [];

/**
 * Questions the screens ask about the device they run on. Everything else is
 * the server's business.
 */
const DEVICE: Record<string, () => unknown> = {
  get_platform_capabilities: () => ({
    platform: 'web',
    mobile: false,
    ai: false,
    downloaders: false,
    pdf: false,
    documents: true,
    updater: false,
    local_import: false,
    extensions: [],
  }),
  // There is no such folder, but the reader waits for a name.
  get_base_path: () => '/browser',
  get_app_version: async () =>
    ((await client().info()) as { version: string }).version,
  take_pending_open_file: none,
  // Nothing is measured in the browser, so nothing is asked either.
  get_analytics_consent: () => ({ usage: false, errors: false }),
  check_ai_model: no,
  check_upscaler_model: no,
  check_pdfium: no,
  jellyfin_list_servers: empty,
  jellyfin_offline_list: empty,
  sync_peers: empty,
};

export async function invoke<T>(
  command: string,
  args: InvokeArgs = {}
): Promise<T> {
  const device = DEVICE[command];
  if (device) return (await device()) as T;
  if (!client().supports(command)) {
    throw `Not available in the browser: ${command}`;
  }
  try {
    return (await client().call(command, args)) as T;
  } catch (e) {
    if (e === 'unauthorized') window.dispatchEvent(new Event(SIGNED_OUT));
    throw e;
  }
}

export const convertFileSrc = (path: string): string =>
  client().mediaUrl(path) ?? path;
