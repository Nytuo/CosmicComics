import * as React from 'react';
import { useTranslation } from 'react-i18next';
import { LogIn, RefreshCw, Server, Settings2, ShieldAlert } from 'lucide-react';
import { Badge } from '@/components/ui/badge.tsx';
import { Button } from '@/components/ui/button.tsx';
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card.tsx';
import { ToasterHandler } from '@/components/common/ToasterHandler.tsx';
import * as CosmicAPI from '@/API/CosmicAPI';
import type { CosmicServerInfo, ServerLibrary } from '@/API/CosmicAPI';
import { cosmicServers } from '@/lib/backend';
import CosmicServerDialog from './CosmicServerDialog.tsx';
import ServerManageDialog from './ServerManageDialog.tsx';

interface ServerState {
  server: CosmicServerInfo;
  libraries: ServerLibrary[];
  expired: boolean;
  error?: string;
}

async function inspect(server: CosmicServerInfo): Promise<ServerState> {
  try {
    const current = await CosmicAPI.refreshServer(server.id);
    const libraries = await CosmicAPI.serverApi(server.id).libraries();
    return { server: current, libraries, expired: false };
  } catch (e) {
    const expired = CosmicAPI.isUnauthorized(e);
    return {
      server,
      libraries: [],
      expired,
      error: expired ? undefined : String(e),
    };
  }
}

/** The Cosmic Comics servers this app is linked to. */
export default function CosmicServersSection({
  adding,
  onAddClose,
  onCount,
}: {
  adding: boolean;
  onAddClose: () => void;
  onCount: (count: number) => void;
}) {
  const { t } = useTranslation();
  const [servers, setServers] = React.useState<ServerState[]>([]);
  const [loading, setLoading] = React.useState(true);
  const [dialog, setDialog] = React.useState<{ open: boolean; url?: string }>({
    open: false,
  });
  const [managed, setManaged] = React.useState<CosmicServerInfo | null>(null);

  const refresh = React.useCallback(async () => {
    setLoading(true);
    try {
      setServers(await Promise.all((await cosmicServers()).map(inspect)));
    } finally {
      setLoading(false);
    }
  }, []);

  React.useEffect(() => {
    refresh();
  }, [refresh]);

  React.useEffect(() => {
    if (!loading) onCount(servers.length);
  }, [loading, servers.length, onCount]);

  const closeDialog = () => {
    setDialog({ open: false });
    onAddClose();
  };

  async function onSignedIn(server: CosmicServerInfo) {
    closeDialog();
    ToasterHandler(t('server_connected_to', { name: server.name }), 'success');
    await refresh();
  }

  async function remove(server: CosmicServerInfo) {
    try {
      await CosmicAPI.removeServer(server.id);
      ToasterHandler(t('server_removed'), 'success');
      await refresh();
    } catch (e) {
      ToasterHandler(String(e), 'error');
    }
  }

  return (
    <section className="space-y-4 empty:hidden">
      {servers.length > 0 && (
        <h3 className="text-xl font-semibold tracking-tight">
          {t('server_servers')}
        </h3>
      )}

      <div className="grid gap-4 empty:hidden xl:grid-cols-2 2xl:grid-cols-3">
        {servers.map(({ server, libraries, expired, error }) => (
          <Card key={server.id}>
            <CardHeader className="pb-3">
              <div className="flex items-start justify-between gap-2 flex-wrap">
                <div className="flex items-center gap-2 min-w-0">
                  <Server className="h-5 w-5 text-muted-foreground shrink-0" />
                  <CardTitle className="text-base truncate">
                    {server.name}
                  </CardTitle>
                  {server.user.role === 'admin' && (
                    <Badge variant="secondary">{t('server_role_admin')}</Badge>
                  )}
                </div>
                <div className="flex gap-1 shrink-0">
                  <Button
                    variant="ghost"
                    size="icon"
                    className="h-8 w-8"
                    title={t('server_refresh')}
                    aria-label={t('server_refresh')}
                    disabled={loading}
                    onClick={refresh}
                  >
                    <RefreshCw
                      className={'h-4 w-4' + (loading ? ' animate-spin' : '')}
                    />
                  </Button>
                  {!expired && !error && (
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-8 w-8"
                      title={t('server_manage')}
                      aria-label={t('server_manage')}
                      onClick={() => setManaged(server)}
                    >
                      <Settings2 className="h-4 w-4" />
                    </Button>
                  )}
                  <Button
                    variant="ghost"
                    size="sm"
                    className="text-destructive hover:text-destructive"
                    onClick={() => remove(server)}
                  >
                    {t('server_sign_out')}
                  </Button>
                </div>
              </div>
              <CardDescription className="truncate" title={server.url}>
                {server.user.name} · {server.url} · v{server.version}
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-3">
              {expired && (
                <div className="flex flex-wrap items-center gap-3 rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm">
                  <span className="flex-1">{t('server_session_expired')}</span>
                  <Button
                    size="sm"
                    onClick={() => setDialog({ open: true, url: server.url })}
                  >
                    <LogIn className="mr-2 h-4 w-4" />
                    {t('server_sign_in')}
                  </Button>
                </div>
              )}
              {error && <p className="text-sm text-destructive">{error}</p>}
              {server.url.startsWith('http://') && (
                <p className="flex items-center gap-2 text-xs text-muted-foreground">
                  <ShieldAlert className="h-3.5 w-3.5 shrink-0" />
                  {t('server_not_encrypted')}
                </p>
              )}
              {libraries.length > 0 ? (
                <div className="flex flex-wrap gap-1.5">
                  {libraries.map((library) => (
                    <Badge key={library.id} variant="outline">
                      {library.name}
                    </Badge>
                  ))}
                </div>
              ) : (
                !expired &&
                !error && (
                  <p className="text-sm text-muted-foreground">
                    {t('server_no_libraries')}
                  </p>
                )
              )}
            </CardContent>
          </Card>
        ))}
      </div>

      <CosmicServerDialog
        open={dialog.open || adding}
        prefillUrl={dialog.url}
        onClose={closeDialog}
        onSignedIn={onSignedIn}
      />
      {managed && (
        <ServerManageDialog
          serverId={managed.id}
          serverName={managed.name}
          serverUrl={managed.url}
          user={managed.user}
          onClose={() => {
            setManaged(null);
            refresh();
          }}
        />
      )}
    </section>
  );
}
