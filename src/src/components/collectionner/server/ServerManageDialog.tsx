import * as React from 'react';
import { useTranslation } from 'react-i18next';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog.tsx';
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '@/components/ui/tabs.tsx';
import { serverApi, type ServerUser } from '@/API/CosmicAPI';
import AnalysisPanel from './AnalysisPanel.tsx';
import BackupPanel from '../care/BackupPanel.tsx';
import DuplicatesPanel from '../care/DuplicatesPanel.tsx';
import LibrariesPanel from './LibrariesPanel.tsx';
import UsersPanel from './UsersPanel.tsx';
import KeysPanel from './KeysPanel.tsx';
import AccountPanel from './AccountPanel.tsx';
import TrackerPanel from './TrackerPanel.tsx';
import AppKeysPanel from './AppKeysPanel.tsx';

/** Administration of a server, and the user's own account on it. */
export default function ServerManageDialog({
  serverId,
  serverName,
  serverUrl,
  user,
  onClose,
}: {
  /** `null` for the server the browser client was loaded from. */
  serverId: string | null;
  serverName: string;
  serverUrl: string;
  user: ServerUser;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const api = React.useMemo(() => serverApi(serverId), [serverId]);
  const admin = user.role === 'admin';

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="w-[95vw] max-h-[90svh] overflow-y-auto sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{serverName}</DialogTitle>
          <DialogDescription>
            {t('server_signed_in_as', { name: user.name })}
          </DialogDescription>
        </DialogHeader>
        {admin ? (
          <Tabs defaultValue="libraries">
            <TabsList className="!h-auto w-full flex-wrap *:h-7 *:flex-none">
              <TabsTrigger value="libraries">
                {t('server_libraries')}
              </TabsTrigger>
              <TabsTrigger value="pages">{t('analysis_title')}</TabsTrigger>
              <TabsTrigger value="users">{t('server_users')}</TabsTrigger>
              <TabsTrigger value="keys">{t('server_keys')}</TabsTrigger>
              <TabsTrigger value="care">{t('care_title')}</TabsTrigger>
              <TabsTrigger value="apps">{t('appkeys_title')}</TabsTrigger>
              <TabsTrigger value="account">{t('server_account')}</TabsTrigger>
            </TabsList>
            <TabsContent value="libraries" className="pt-3">
              <LibrariesPanel api={api} />
            </TabsContent>
            <TabsContent value="pages" className="pt-3">
              <AnalysisPanel api={api} />
            </TabsContent>
            <TabsContent value="users" className="pt-3">
              <UsersPanel api={api} self={user} />
            </TabsContent>
            <TabsContent value="keys" className="pt-3">
              <KeysPanel api={api} />
            </TabsContent>
            <TabsContent value="care" className="pt-3">
              <div className="space-y-8">
                <BackupPanel api={api.care} local={false} />
                <DuplicatesPanel api={api.care} />
              </div>
            </TabsContent>
            <TabsContent value="apps" className="pt-3">
              <AppKeysPanel api={api} url={serverUrl} />
            </TabsContent>
            <TabsContent value="account" className="pt-3">
              <div className="space-y-6">
                <AccountPanel api={api} />
                <TrackerPanel api={api.tracker} />
              </div>
            </TabsContent>
          </Tabs>
        ) : (
          <Tabs defaultValue="apps">
            <TabsList className="w-full">
              <TabsTrigger value="apps">{t('appkeys_title')}</TabsTrigger>
              <TabsTrigger value="account">{t('server_account')}</TabsTrigger>
            </TabsList>
            <TabsContent value="apps" className="pt-3">
              <AppKeysPanel api={api} url={serverUrl} />
            </TabsContent>
            <TabsContent value="account" className="pt-3">
              <div className="space-y-6">
                <AccountPanel api={api} />
                <TrackerPanel api={api.tracker} />
              </div>
            </TabsContent>
          </Tabs>
        )}
      </DialogContent>
    </Dialog>
  );
}
