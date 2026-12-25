import {
  convertFileSrc as nativeFileSrc,
  invoke as nativeInvoke,
  type InvokeArgs,
  type InvokeOptions,
} from '@tauri-apps/api/core';
import type { CosmicServerInfo } from '@/API/CosmicAPI';
import { isForceOffline } from '@/API/forceOffline';
import { IS_WEB, webUser } from '@/lib/platform';

/**
 * Where the screens' commands go.
 *
 * Items of a Cosmic Comics server carry its id (`book:abc@<server>`,
 * `/@cosmic/<server>/...`), so a command about one is sent to that server and
 * everything else stays local. Lists are gathered from both. In the browser
 * client there is a single server behind `nativeInvoke`, and nothing is marked.
 */

const SERVER_PATH = /^\/@cosmic\/(\w+)\//;
const SERVER_ID =
  /^(?:book|series|bookmark|scan_path|list|annotation):[^@]+@(\w+)$/;

/** Commands that answer with a list, gathered from every library. */
const LISTS = new Set([
  'get_all_books',
  'get_all_series',
  'get_bookmarks',
  'get_lists',
  'get_annotations',
  'get_text_coverage',
  'search_text',
]);

let servers: Promise<CosmicServerInfo[]> | null = null;
let known: CosmicServerInfo[] = [];

export function cosmicServers(): Promise<CosmicServerInfo[]> {
  if (IS_WEB) return Promise.resolve([]);
  servers ??= nativeInvoke<CosmicServerInfo[]>('cosmic_list_servers')
    .then((list) => (known = list ?? []))
    .catch(() => []);
  return servers;
}

/** Servers already loaded, for code that cannot wait. */
export const knownCosmicServers = () => known;

/** To call after signing in to a server, or removing one. */
export function forgetCosmicServers() {
  servers = null;
}

/** The server an item id or a path belongs to. */
export function serverOf(value: string | null | undefined): string | null {
  if (!value) return null;
  return (SERVER_PATH.exec(value) ?? SERVER_ID.exec(value))?.[1] ?? null;
}

/** Whether an item lives on a server, and not on this device. */
export const isServerItem = (idOrPath: string | null | undefined) =>
  IS_WEB || serverOf(idOrPath) !== null;

/** Whether the user may change, rematch or remove an item. */
export function canEdit(idOrPath: string | null | undefined): boolean {
  const mayEdit = (user?: { role: string; can_edit: boolean } | null) =>
    !!user && (user.role === 'admin' || user.can_edit);
  if (IS_WEB) return mayEdit(webUser());
  const server = serverOf(idOrPath);
  return !server || mayEdit(known.find((s) => s.id === server)?.user);
}

function targetServer(args: unknown): string | null {
  if (typeof args === 'string') return serverOf(args);
  if (!args || typeof args !== 'object' || ArrayBuffer.isView(args)) {
    return null;
  }
  for (const value of Object.values(args)) {
    const server = targetServer(value);
    if (server) return server;
  }
  return null;
}

export const callServer = <T>(
  serverId: string,
  command: string,
  args: unknown = {}
): Promise<T> =>
  nativeInvoke<T>('cosmic_call', {
    serverId,
    command,
    args,
    // The books kept on the device then answer, as they do by themselves when
    // the server cannot be reached.
    offline: isForceOffline(),
  });

/** One unreachable server must not keep the rest of the library waiting. */
async function listFrom<T>(server: string, command: string, args: unknown) {
  try {
    return await callServer<T[]>(server, command, args);
  } catch (e) {
    console.warn(`[cosmic] ${command} failed on ${server}:`, e);
    return [];
  }
}

export async function invoke<T>(
  command: string,
  args?: InvokeArgs,
  options?: InvokeOptions
): Promise<T> {
  if (IS_WEB) return nativeInvoke<T>(command, args, options);

  const server = targetServer(args);
  if (server) return callServer<T>(server, command, args);

  const local = nativeInvoke<T>(command, args, options);
  if (!LISTS.has(command)) return local;

  const remote = (await cosmicServers()).map((s) =>
    listFrom<unknown>(s.id, command, args)
  );
  const [first, ...others] = await Promise.all([local, ...remote]);
  return [first, ...others].flat() as T;
}

/** Address of a file, a page or a cover, wherever it is. */
export function convertFileSrc(path: string): string {
  return !IS_WEB && SERVER_PATH.test(path)
    ? nativeFileSrc(path, 'cosmicsrv')
    : nativeFileSrc(path);
}
