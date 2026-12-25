import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface PluginManifest {
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  homepage: string;
  /** Sites it may reach. */
  hosts: string[];
  settings: { key: string; label: string; secret: boolean; default: string }[];
}

export interface InstalledPlugin extends PluginManifest {
  url: string | null;
  enabled: boolean;
  values: Record<string, string>;
}

/** A plugin as it would be installed. */
export interface PluginOffer {
  key: string;
  manifest: PluginManifest;
  installed: string | null;
  new_hosts: string[];
}

export interface ListedPlugin {
  id: string;
  name: string;
  description: string;
  version: string;
  /** Empty when it comes with the app. */
  url: string;
  catalog: string;
}

export interface PluginCatalogs {
  plugins: ListedPlugin[];
  catalogs: string[];
  failed: string[];
}

export interface PluginItem {
  id: string;
  title: string;
  subtitle: string | null;
  cover: string | null;
}

export interface PluginChapter {
  id: string;
  title: string;
  number: string | null;
  volume: string | null;
  language: string | null;
  group: string | null;
  date: string | null;
  cover: string | null;
}

export interface PluginDetails {
  id: string;
  title: string;
  cover: string | null;
  description: string | null;
  writers: string[];
  artists: string[];
  genres: string[];
  year: string | null;
  status: string | null;
  chapters: PluginChapter[];
}

export interface PluginProgress {
  plugin: string;
  chapter: string;
  done: number;
  total: number;
}

export const listPlugins = () => invoke<InstalledPlugin[]>('plugin_list');
export const inspectPlugin = (from: { url?: string; source?: string }) =>
  invoke<PluginOffer>('plugin_inspect', from);
/** Installs exactly what `inspectPlugin` showed. */
export const installPlugin = (key: string) =>
  invoke<void>('plugin_install', { key });
export const removePlugin = (id: string) =>
  invoke<void>('plugin_remove', { id });
export const setPluginEnabled = (id: string, enabled: boolean) =>
  invoke<void>('plugin_set_enabled', { id, enabled });
export const savePluginSettings = (
  id: string,
  values: Record<string, string>
) => invoke<void>('plugin_save_settings', { id, values });
export const pluginCatalog = () => invoke<PluginCatalogs>('plugin_catalog');
export const setPluginCatalog = (url: string, listed: boolean) =>
  invoke<void>('plugin_set_catalog', { url, listed });

/** Reads a plugin of a catalog, or one that comes with the app. */
export const inspectListed = async (plugin: ListedPlugin) =>
  inspectPlugin(
    plugin.url
      ? { url: plugin.url }
      : { source: await invoke<string>('plugin_included', { id: plugin.id }) }
  );

/** What is new, or what matches `query`. */
export const browsePlugin = (id: string, query: string) =>
  invoke<PluginItem[]>('plugin_browse', { id, query });
export const pluginDetails = (id: string, item: string) =>
  invoke<PluginDetails>('plugin_details', { id, item });
/** Downloads a chapter into the library, and returns where the file is. */
export const downloadFromPlugin = (
  id: string,
  series: PluginDetails,
  chapter: PluginChapter
) => invoke<string>('plugin_download', { id, series, chapter });
export const onPluginProgress = (handler: (p: PluginProgress) => void) =>
  listen<PluginProgress>('plugin-download', ({ payload }) => handler(payload));
