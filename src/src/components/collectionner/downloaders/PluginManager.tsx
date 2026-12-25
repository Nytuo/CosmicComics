import * as React from 'react';
import { useTranslation } from 'react-i18next';
import {
  FileUp,
  Globe,
  Plus,
  RefreshCw,
  Settings2,
  ShieldAlert,
  Trash2,
  X,
} from 'lucide-react';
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
import { Switch } from '@/components/ui/switch.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as PluginAPI from '@/API/PluginAPI';
import type { BuiltIn } from './builtIn.ts';

const newer = (offered: string, installed: string) =>
  offered.localeCompare(installed, undefined, { numeric: true }) > 0;

/** What a plugin is and which sites it reaches, to agree with or not. */
function Offer({
  offer,
  onDone,
}: {
  offer: PluginAPI.PluginOffer;
  onDone: (installed: boolean) => void;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = React.useState(false);
  const { manifest } = offer;
  const install = async () => {
    setBusy(true);
    try {
      await PluginAPI.installPlugin(offer.key);
      onDone(true);
    } catch (e) {
      ToasterHandler(String(e), 'error');
      setBusy(false);
    }
  };
  return (
    <section className="space-y-3 rounded-lg border-2 p-4">
      <div>
        <h3 className="font-semibold">
          {manifest.name} {manifest.version}
        </h3>
        <p className="text-sm text-muted-foreground">
          {[manifest.description, manifest.author].filter(Boolean).join(' · ')}
        </p>
      </div>
      <div className="text-sm">
        <p className="flex items-center gap-2 font-medium">
          <Globe className="size-4" />
          {t('plugin_hosts')}
        </p>
        <ul className="list-inside list-disc pl-1">
          {manifest.hosts.map((host) => (
            <li key={host} className="font-mono text-xs leading-6">
              {host}
              {offer.installed && offer.new_hosts.includes(host) && (
                <strong className="pl-2 font-sans">{t('plugin_new')}</strong>
              )}
            </li>
          ))}
        </ul>
      </div>
      <p className="flex gap-2 text-sm text-muted-foreground">
        <ShieldAlert className="size-4 shrink-0" />
        {t('plugin_warning')}
      </p>
      <div className="flex gap-2">
        <Button size="sm" onClick={install} disabled={busy}>
          {t(offer.installed ? 'plugin_update' : 'plugin_install')}
        </Button>
        <Button size="sm" variant="outline" onClick={() => onDone(false)}>
          {t('cancel')}
        </Button>
      </div>
    </section>
  );
}

function PluginSettings({
  plugin,
  onSaved,
}: {
  plugin: PluginAPI.InstalledPlugin;
  onSaved: () => void;
}) {
  const { t } = useTranslation();
  const [values, setValues] = React.useState(plugin.values);
  return (
    <form
      className="space-y-3 pt-3"
      onSubmit={async (e) => {
        e.preventDefault();
        try {
          await PluginAPI.savePluginSettings(plugin.id, values);
          onSaved();
        } catch (error) {
          ToasterHandler(String(error), 'error');
        }
      }}
    >
      {plugin.settings.map((setting) => {
        const id = `plugin-${plugin.id}-${setting.key}`;
        return (
          <div key={setting.key} className="space-y-1">
            <Label htmlFor={id}>{setting.label}</Label>
            <Input
              id={id}
              type={setting.secret ? 'password' : 'text'}
              autoComplete="off"
              value={values[setting.key] ?? ''}
              onChange={(e) =>
                setValues((all) => ({ ...all, [setting.key]: e.target.value }))
              }
            />
          </div>
        );
      })}
      <Button size="sm" type="submit">
        {t('save')}
      </Button>
    </form>
  );
}

interface PluginManagerProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  plugins: PluginAPI.InstalledPlugin[];
  onChanged: () => void;
  builtIn: BuiltIn[];
  hidden: string[];
  onHide: (id: string, hidden: boolean) => void;
}

/** Adds, updates, sets up and removes downloaders. */
export default function PluginManager({
  open,
  onOpenChange,
  plugins,
  onChanged,
  builtIn,
  hidden,
  onHide,
}: PluginManagerProps) {
  const { t } = useTranslation();
  const [catalogs, setCatalogs] =
    React.useState<PluginAPI.PluginCatalogs | null>(null);
  const [offer, setOffer] = React.useState<PluginAPI.PluginOffer | null>(null);
  const [address, setAddress] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const [settingUp, setSettingUp] = React.useState<string | null>(null);
  const file = React.useRef<HTMLInputElement>(null);

  const loadCatalogs = React.useCallback(
    () =>
      PluginAPI.pluginCatalog()
        .then(setCatalogs)
        .catch((e) => ToasterHandler(String(e), 'error')),
    []
  );
  React.useEffect(() => {
    if (open) void loadCatalogs();
  }, [open, loadCatalogs]);

  const attempt = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    } finally {
      setBusy(false);
    }
  };
  const look = (read: () => Promise<PluginAPI.PluginOffer>) =>
    attempt(async () => setOffer(await read()));

  // A plugin's address ends in `.js`, a catalog's in `.json`.
  const add = (event: React.FormEvent) => {
    event.preventDefault();
    const url = address.trim();
    if (/\.json([?#].*)?$/.test(url)) {
      void attempt(async () => {
        await PluginAPI.setPluginCatalog(url, true);
        setAddress('');
        await loadCatalogs();
      });
    } else {
      void look(() => PluginAPI.inspectPlugin({ url }));
    }
  };

  const installed = new Map(plugins.map((p) => [p.id, p]));
  const available = (catalogs?.plugins ?? []).filter(
    (p) => !installed.has(p.id)
  );
  const updateOf = (plugin: PluginAPI.InstalledPlugin) =>
    catalogs?.plugins.find(
      (p) => p.id === plugin.id && p.url && newer(p.version, plugin.version)
    );

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setOffer(null);
        onOpenChange(next);
      }}
    >
      <DialogContent className="sm:w-[min(94vw,680px)]">
        <DialogHeader>
          <DialogTitle>{t('plugin_manage')}</DialogTitle>
          <DialogDescription>{t('plugin_manage_hint')}</DialogDescription>
        </DialogHeader>

        {offer ? (
          <Offer
            key={offer.key}
            offer={offer}
            onDone={(done) => {
              setOffer(null);
              if (!done) return;
              setAddress('');
              onChanged();
            }}
          />
        ) : (
          <div className="space-y-6">
            <section className="space-y-2">
              <h3 className="text-sm font-semibold">{t('plugin_installed')}</h3>
              <ul className="divide-y rounded-lg border">
                {plugins.map((plugin) => {
                  const update = updateOf(plugin);
                  return (
                    <li key={plugin.id} className="p-3">
                      <div className="flex items-center gap-2">
                        <div className="min-w-0 flex-1">
                          <p className="truncate font-medium">
                            {plugin.name}{' '}
                            <span className="text-xs font-normal text-muted-foreground">
                              {plugin.version}
                            </span>
                          </p>
                          <p className="truncate text-xs text-muted-foreground">
                            {plugin.description}
                          </p>
                        </div>
                        {update && (
                          <Button
                            size="sm"
                            disabled={busy}
                            onClick={() =>
                              look(() => PluginAPI.inspectListed(update))
                            }
                          >
                            <RefreshCw className="size-4" />
                            {t('plugin_update')}
                          </Button>
                        )}
                        {!update && plugin.url?.startsWith('http') && (
                          <Button
                            size="icon"
                            variant="ghost"
                            disabled={busy}
                            aria-label={t('plugin_check')}
                            title={t('plugin_check')}
                            onClick={() =>
                              look(() =>
                                PluginAPI.inspectPlugin({ url: plugin.url! })
                              )
                            }
                          >
                            <RefreshCw className="size-4" />
                          </Button>
                        )}
                        {plugin.settings.length > 0 && (
                          <Button
                            size="icon"
                            variant="ghost"
                            aria-label={t('settings')}
                            aria-expanded={settingUp === plugin.id}
                            onClick={() =>
                              setSettingUp((id) =>
                                id === plugin.id ? null : plugin.id
                              )
                            }
                          >
                            <Settings2 className="size-4" />
                          </Button>
                        )}
                        <Button
                          size="icon"
                          variant="ghost"
                          disabled={busy}
                          aria-label={t('plugin_remove', { name: plugin.name })}
                          onClick={() =>
                            attempt(async () => {
                              await PluginAPI.removePlugin(plugin.id);
                              onChanged();
                            })
                          }
                        >
                          <Trash2 className="size-4" />
                        </Button>
                        <Switch
                          aria-label={plugin.name}
                          checked={plugin.enabled}
                          onCheckedChange={(on) =>
                            attempt(async () => {
                              await PluginAPI.setPluginEnabled(plugin.id, on);
                              onChanged();
                            })
                          }
                        />
                      </div>
                      {settingUp === plugin.id && (
                        <PluginSettings
                          plugin={plugin}
                          onSaved={() => {
                            setSettingUp(null);
                            onChanged();
                          }}
                        />
                      )}
                    </li>
                  );
                })}
                {builtIn.map(({ id, name }) => (
                  <li key={id} className="flex items-center gap-2 p-3">
                    <div className="min-w-0 flex-1">
                      <p className="truncate font-medium">{name}</p>
                      <p className="text-xs text-muted-foreground">
                        {t('plugin_built_in')}
                      </p>
                    </div>
                    <Switch
                      aria-label={name}
                      checked={!hidden.includes(id)}
                      onCheckedChange={(on) => onHide(id, !on)}
                    />
                  </li>
                ))}
              </ul>
            </section>

            <section className="space-y-2">
              <h3 className="text-sm font-semibold">{t('plugin_available')}</h3>
              {!catalogs ? (
                <Spinner className="size-5" />
              ) : available.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  {t('plugin_none_available')}
                </p>
              ) : (
                <ul className="divide-y rounded-lg border">
                  {available.map((plugin) => (
                    <li
                      key={`${plugin.catalog}:${plugin.id}`}
                      className="flex items-center gap-2 p-3"
                    >
                      <div className="min-w-0 flex-1">
                        <p className="truncate font-medium">{plugin.name}</p>
                        <p className="truncate text-xs text-muted-foreground">
                          {[plugin.description, plugin.catalog]
                            .filter(Boolean)
                            .join(' · ')}
                        </p>
                      </div>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() =>
                          look(() => PluginAPI.inspectListed(plugin))
                        }
                      >
                        <Plus className="size-4" />
                        {t('plugin_add')}
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
              {catalogs?.catalogs.map((url) => (
                <p key={url} className="flex items-center gap-2 text-xs">
                  <span className="min-w-0 flex-1 truncate font-mono">
                    {url}
                  </span>
                  <Button
                    size="icon"
                    variant="ghost"
                    aria-label={t('plugin_remove', { name: url })}
                    onClick={() =>
                      attempt(async () => {
                        await PluginAPI.setPluginCatalog(url, false);
                        await loadCatalogs();
                      })
                    }
                  >
                    <X className="size-4" />
                  </Button>
                </p>
              ))}
              {catalogs?.failed.map((failure) => (
                <p
                  key={failure}
                  className="text-xs break-all text-muted-foreground"
                >
                  {failure}
                </p>
              ))}
            </section>

            <section className="space-y-2">
              <h3 className="text-sm font-semibold">{t('plugin_from')}</h3>
              <form onSubmit={add} className="flex gap-2">
                <Input
                  type="url"
                  required
                  aria-label={t('plugin_from')}
                  placeholder="https://…/plugin.js"
                  value={address}
                  onChange={(e) => setAddress(e.target.value)}
                />
                <Button type="submit" disabled={busy}>
                  {t('plugin_add')}
                </Button>
                <input
                  ref={file}
                  type="file"
                  accept=".js"
                  hidden
                  onChange={async (e) => {
                    const source = await e.target.files?.[0]?.text();
                    if (file.current) file.current.value = '';
                    if (source) {
                      void look(() => PluginAPI.inspectPlugin({ source }));
                    }
                  }}
                />
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => file.current?.click()}
                >
                  <FileUp className="size-4" />
                  {t('plugin_file')}
                </Button>
              </form>
              <p className="text-xs text-muted-foreground">
                {t('plugin_from_hint')}
              </p>
            </section>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
