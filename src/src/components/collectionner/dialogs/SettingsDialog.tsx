import * as React from 'react';
import { useTranslation } from 'react-i18next';
import i18next from 'i18next';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog.tsx';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select.tsx';
import { Button } from '@/components/ui/button.tsx';
import { Label } from '@/components/ui/label.tsx';
import { Input } from '@/components/ui/input.tsx';
import { Switch } from '@/components/ui/switch.tsx';
import {
  type AnalyticsConsent,
  getAnalyticsConsent,
  setAnalyticsConsent,
} from '@/utils/analytics.ts';
import { setTheme } from '@/utils/Common.ts';
import { cn } from '@/lib/utils';
import {
  Archive,
  Check,
  Eye,
  EyeOff,
  BookCheck,
  KeyRound,
  Loader2,
  Palette,
  Globe,
  Radio,
  Sparkles,
  Shield,
  Info,
  Settings,
  Download,
  Trash2,
  ExternalLink,
  BrainCircuit,
  CheckCircle2,
  XCircle,
  RefreshCw,
  Cloud,
} from 'lucide-react';
import {
  getCredentialDefinitions,
  getApiCredentials,
  saveApiCredentials,
  conferoTestConnection,
  conferoFullSync,
  type CredentialDefinition,
} from '@/API/TauriAPI.ts';
import { invoke } from '@tauri-apps/api/core';
import { IS_WEB } from '@/lib/platform';
import { openUrl } from '@tauri-apps/plugin-opener';
import { careApi } from '@/API/CareAPI';
import BackupPanel from '../care/BackupPanel.tsx';
import DuplicatesPanel from '../care/DuplicatesPanel.tsx';
import { trackerApi } from '@/API/TrackerAPI';
import TrackerPanel from '../server/TrackerPanel.tsx';
import UpscalerModelDownloadModal from '@/components/common/UpscalerModelDownloadModal.tsx';
import { usePlatform } from '@/hooks/use-platform.ts';
import ModelDownloadModal from '@/components/common/ModelDownloadModal.tsx';

interface ThemeOption {
  id: string;
  label: string;
  colors: { bg: string; primary: string; accent: string };
}

const themes: ThemeOption[] = [
  {
    id: 'dark',
    label: 'Dark',
    colors: { bg: '#0a0a0a', primary: '#ffffff', accent: '#464ce8' },
  },
  {
    id: 'light',
    label: 'Light',
    colors: { bg: '#ffffff', primary: '#cccdce', accent: '#464ce8' },
  },
  {
    id: 'OLED',
    label: 'OLED',
    colors: { bg: '#000000', primary: '#ffffff', accent: '#464ce8' },
  },
  {
    id: 'blue',
    label: 'Blue',
    colors: { bg: '#0a1628', primary: '#90caf9', accent: '#1565c0' },
  },
  {
    id: 'red',
    label: 'Red',
    colors: { bg: '#1a0a0a', primary: '#ef5350', accent: '#b71c1c' },
  },
  {
    id: 'green',
    label: 'Green',
    colors: { bg: '#0a1a0a', primary: '#66bb6a', accent: '#2e7d32' },
  },
  {
    id: 'sith',
    label: 'Sith',
    colors: { bg: '#0a0000', primary: '#ff1744', accent: '#d50000' },
  },
  {
    id: 'jedi',
    label: 'Jedi',
    colors: { bg: '#0a0f1a', primary: '#29b6f6', accent: '#0288d1' },
  },
  {
    id: 'halloween',
    label: 'Halloween',
    colors: { bg: '#1a0f00', primary: '#ff9800', accent: '#e65100' },
  },
  {
    id: 'xmas',
    label: 'Christmas',
    colors: { bg: '#0a1a0a', primary: '#c62828', accent: '#1b5e20' },
  },
];

type SettingsSection =
  | 'appearance'
  | 'language'
  | 'credentials'
  | 'tracking'
  | 'care'
  | 'streaming'
  | 'ai'
  | 'privacy'
  | 'about';

interface StreamingServerStatus {
  running: boolean;
  port: number;
  lan_addresses: string[];
  client_count: number;
}

const tracker = trackerApi();
const care = careApi();

export default function SettingsDialog({
  onClose,
  onSyncComplete,
  openModal,
}: {
  onClose: () => void;
  onSyncComplete?: () => void;
  openModal: boolean;
}) {
  const { t } = useTranslation();
  const platform = usePlatform();
  const [activeSection, setActiveSection] =
    React.useState<SettingsSection>('appearance');

  // Appearance & Language
  const [language, setLanguage] = React.useState<string>(
    localStorage.getItem('language') ?? 'en'
  );
  const [currentTheme, setCurrentTheme] = React.useState<string>(
    localStorage.getItem('theme') ?? 'dark'
  );

  // API Credentials
  const [credDefs, setCredDefs] = React.useState<CredentialDefinition[]>([]);
  const [credValues, setCredValues] = React.useState<Record<string, string>>(
    {}
  );
  const [revealedFields, setRevealedFields] = React.useState<
    Record<string, boolean>
  >({});
  const [isSavingCreds, setIsSavingCreds] = React.useState(false);
  const [credSaveStatus, setCredSaveStatus] = React.useState<
    'idle' | 'success' | 'error'
  >('idle');

  // Analytics
  const [analytics, setAnalytics] = React.useState<AnalyticsConsent>({
    usage: false,
    errors: false,
  });

  // Streaming Server state
  const [serverRunning, setServerRunning] = React.useState(false);
  const [serverPort, setServerPort] = React.useState(8089);
  const [serverAddrs, setServerAddrs] = React.useState<string[]>([]);
  const [serverLoading, setServerLoading] = React.useState(false);
  const [copiedUrl, setCopiedUrl] = React.useState<string | null>(null);

  // AI Models state
  const [panelModelExists, setPanelModelExists] = React.useState(false);
  const [upscalerModelExists, setUpscalerModelExists] = React.useState(false);
  const [aiStatus, setAiStatus] = React.useState<{
    hardware: string;
    panel_model: { installed: boolean; path: string; size_bytes: number };
    upscaler_model: { installed: boolean; path: string; size_bytes: number };
    upscale_cache_bytes: number;
  } | null>(null);
  const [showUpscalerDownloadModal, setShowUpscalerDownloadModal] =
    React.useState(false);
  const [showPanelDownloadModal, setShowPanelDownloadModal] =
    React.useState(false);
  const [cacheClearStatus, setCacheClearStatus] = React.useState<
    'idle' | 'cleared'
  >('idle');

  // AI Preferences
  const [upscaleFactor, setUpscaleFactor] = React.useState<string>(() => {
    return localStorage.getItem('cosmic_upscale_factor') === '4x' ? '4x' : '2x';
  });

  const changeAnalytics = (patch: Partial<AnalyticsConsent>) => {
    const previous = analytics;
    const next = { ...analytics, ...patch };
    setAnalytics(next);
    setAnalyticsConsent(next).catch(() => setAnalytics(previous));
  };

  function formatBytes(bytes: number): string {
    if (!bytes || bytes === 0) return '0 B';
    const k = 1024;
    const sizes = ['B', 'KB', 'MB', 'GB'];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return `${parseFloat((bytes / Math.pow(k, i)).toFixed(1))} ${sizes[i]}`;
  }

  const loadAiStatus = React.useCallback(() => {
    invoke<any>('get_ai_models_status')
      .then((data) => {
        setAiStatus(data);
        setPanelModelExists(data.panel_model.installed);
        setUpscalerModelExists(data.upscaler_model.installed);
      })
      .catch(() => {
        invoke<boolean>('check_ai_model')
          .then(setPanelModelExists)
          .catch(() => setPanelModelExists(false));
        invoke<boolean>('check_upscaler_model')
          .then(setUpscalerModelExists)
          .catch(() => setUpscalerModelExists(false));
      });
  }, []);

  React.useEffect(() => {
    if (!openModal) return;
    getAnalyticsConsent().then((c) => c && setAnalytics(c));
    if (IS_WEB) return;
    getCredentialDefinitions().then(setCredDefs).catch(console.error);
    getApiCredentials().then(setCredValues).catch(console.error);

    if (!platform.mobile) {
      loadAiStatus();

      // Check Streaming Server
      invoke<StreamingServerStatus>('streaming_server_status')
        .then((status) => {
          setServerRunning(status.running);
          if (status.port) setServerPort(status.port);
          if (status.lan_addresses && status.lan_addresses.length > 0) {
            setServerAddrs(status.lan_addresses);
          }
        })
        .catch(console.error);
    }
  }, [openModal, loadAiStatus, platform.mobile]);

  const handleDeletePanelModel = async () => {
    try {
      await invoke('delete_ai_model');
      loadAiStatus();
    } catch (e) {
      console.error(e);
    }
  };

  const handleDeleteUpscalerModel = async () => {
    try {
      await invoke('delete_upscaler_model');
      loadAiStatus();
    } catch (e) {
      console.error(e);
    }
  };

  const handleCredChange = (key: string, value: string) => {
    setCredValues((prev) => ({ ...prev, [key]: value }));
  };

  const handleToggleReveal = (key: string) => {
    setRevealedFields((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const [conferoStatus, setConferoStatus] = React.useState<
    'idle' | 'testing' | 'syncing' | 'ok' | 'error'
  >('idle');
  const [conferoMsg, setConferoMsg] = React.useState('');

  const handleTestConfero = async () => {
    setConferoStatus('testing');
    setConferoMsg('');
    try {
      setConferoMsg(await conferoTestConnection());
      setConferoStatus('ok');
    } catch (e: any) {
      setConferoStatus('error');
      setConferoMsg(String(e));
    }
  };

  const handleConferoSync = async () => {
    setConferoStatus('syncing');
    setConferoMsg('');
    try {
      const result = await conferoFullSync();
      const parts = [
        `Sent ${result.pushed}`,
        `updated ${result.updated_books + result.updated_series}`,
        `added ${result.inserted_series} from Confero`,
      ];
      if (result.kept_from_confero > 0)
        parts.push(`${result.kept_from_confero} kept as edited in Confero`);
      if (result.skipped_unmapped > 0)
        parts.push(
          `${result.skipped_unmapped} skipped (no match in Confero's catalog)`
        );
      if (result.errors.length > 0) {
        setConferoStatus('error');
        setConferoMsg(
          `${parts.join(' · ')}. Problems: ${result.errors.join('; ')}`
        );
      } else {
        setConferoStatus('ok');
        setConferoMsg(parts.join(' · '));
      }
      onSyncComplete?.();
    } catch (e: any) {
      setConferoStatus('error');
      setConferoMsg(String(e));
    }
  };

  const handleSaveCredentials = async () => {
    setIsSavingCreds(true);
    setCredSaveStatus('idle');
    try {
      await saveApiCredentials(credValues);
      setCredSaveStatus('success');
      setTimeout(() => setCredSaveStatus('idle'), 2500);
    } catch (e) {
      console.error('Failed to save credentials:', e);
      setCredSaveStatus('error');
    } finally {
      setIsSavingCreds(false);
    }
  };

  const toggleStreamingServer = async () => {
    setServerLoading(true);
    try {
      if (serverRunning) {
        await invoke('streaming_server_stop');
        setServerRunning(false);
      } else {
        const res = await invoke<StreamingServerStatus>(
          'streaming_server_start'
        );
        setServerRunning(res.running);
        setServerPort(res.port);
        setServerAddrs(res.lan_addresses);
      }
    } catch (e) {
      console.error(e);
    } finally {
      setServerLoading(false);
    }
  };

  const handleClearUpscaleCache = async () => {
    try {
      await invoke('clear_upscale_cache');
      setCacheClearStatus('cleared');
      loadAiStatus();
      setTimeout(() => setCacheClearStatus('idle'), 2000);
    } catch (e) {
      console.error(e);
    }
  };

  const credsByProvider = React.useMemo(() => {
    const groups: Record<string, CredentialDefinition[]> = {};
    for (const def of credDefs) {
      if (!groups[def.provider]) groups[def.provider] = [];
      groups[def.provider].push(def);
    }
    return groups;
  }, [credDefs]);

  const resolveLanguageNameByCode = (code: string) => {
    switch (code) {
      case 'fr':
        return 'Français';
      case 'en':
        return 'English';
      case 'es':
        return 'Español';
      case 'it':
        return 'Italiano';
      case 'de':
        return 'Deutsch';
      case 'dev':
        return 'Dev';
      default:
        return code;
    }
  };

  const locales = ['en', 'fr', 'es', 'it', 'de', 'dev'];

  const sidebarNavItems: {
    id: SettingsSection;
    label: string;
    icon: React.ElementType;
    badge?: string;
  }[] = [
    {
      id: 'appearance',
      label: t('select_a_theme', 'Appearance'),
      icon: Palette,
    },
    { id: 'language', label: t('select_a_language', 'Language'), icon: Globe },
    ...(!IS_WEB
      ? [
          {
            id: 'credentials' as const,
            label: t('api_credentials', 'API & Scrapers'),
            icon: KeyRound,
          },
          {
            id: 'tracking' as const,
            label: t('tracker_title'),
            icon: BookCheck,
          },
          {
            id: 'care' as const,
            label: t('care_title'),
            icon: Archive,
          },
        ]
      : []),
    ...(!platform.mobile && !IS_WEB
      ? [
          {
            id: 'streaming' as const,
            label: 'Stream to Mobile App',
            icon: Radio,
            badge: serverRunning ? 'ON' : undefined,
          },
          {
            id: 'ai' as const,
            label: 'AI & Upscaling',
            icon: Sparkles,
            badge: upscalerModelExists ? 'Ready' : undefined,
          },
        ]
      : []),
    ...(!IS_WEB
      ? [{ id: 'privacy' as const, label: 'Privacy & Data', icon: Shield }]
      : []),
    { id: 'about', label: t('about', 'About'), icon: Info },
  ];

  const activeItem =
    sidebarNavItems.find((item) => item.id === activeSection) ??
    sidebarNavItems[0];

  return (
    <>
      <UpscalerModelDownloadModal
        open={showUpscalerDownloadModal}
        onOpenChange={setShowUpscalerDownloadModal}
        onDownloaded={() => setUpscalerModelExists(true)}
      />
      {showPanelDownloadModal && <ModelDownloadModal />}

      <Dialog
        adaptive={false}
        open={openModal}
        onOpenChange={(isOpen) => {
          if (!isOpen) onClose();
        }}
      >
        <DialogContent
          className="w-[calc(100vw-1rem)] sm:w-[94vw] lg:w-[min(94vw,1100px)] max-w-[1240px] h-[min(88dvh,760px)] min-h-0 p-0 gap-0 overflow-hidden flex flex-col md:flex-row bg-background border-border shadow-2xl"
          showCloseButton={true}
        >
          {/* Left Sidebar (Full Height - No Top/Bottom Gap) */}
          <aside className="w-full md:w-60 lg:w-64 border-b md:border-b-0 md:border-r border-border bg-muted/20 flex flex-col shrink-0 h-auto md:h-full overflow-hidden">
            {/* Sidebar Brand Header */}
            <div className="p-4 border-b border-border/60 flex items-center gap-2.5 shrink-0 bg-muted/10">
              <div className="h-8 w-8 rounded-lg bg-primary/10 text-primary flex items-center justify-center shrink-0">
                <Settings className="h-4 w-4" />
              </div>
              <div className="min-w-0 flex-1">
                <DialogTitle className="text-sm font-semibold tracking-tight text-foreground truncate">
                  {t('settings')}
                </DialogTitle>
                <p className="text-[11px] text-muted-foreground truncate">
                  Preferences & AI
                </p>
              </div>
            </div>

            {/* Sidebar Navigation */}
            <nav className="flex md:flex-col gap-1 p-2 flex-1 overflow-x-auto md:overflow-y-auto">
              {sidebarNavItems.map((item) => {
                const Icon = item.icon;
                const isActive = activeSection === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    aria-current={isActive ? 'page' : undefined}
                    onClick={() => setActiveSection(item.id)}
                    className={cn(
                      'flex items-center justify-between px-3 py-2 rounded-lg text-xs font-medium transition-all text-left whitespace-nowrap md:whitespace-normal shrink-0 md:shrink',
                      isActive
                        ? 'bg-primary text-primary-foreground font-semibold'
                        : 'text-muted-foreground hover:bg-muted/50 hover:text-foreground'
                    )}
                  >
                    <div className="flex items-center gap-2.5">
                      {item.id !== 'streaming' && (
                        <Icon
                          className={cn(
                            'h-4 w-4 shrink-0',
                            isActive
                              ? 'text-primary-foreground'
                              : 'text-muted-foreground'
                          )}
                        />
                      )}
                      <span>{item.label}</span>
                    </div>
                    {item.badge && (
                      <span
                        className={cn(
                          'ml-2 px-1.5 py-0.5 rounded-full text-[10px] font-bold leading-none',
                          isActive
                            ? 'bg-primary-foreground/20 text-primary-foreground'
                            : 'bg-emerald-500/10 text-emerald-500'
                        )}
                      >
                        {item.badge}
                      </span>
                    )}
                  </button>
                );
              })}
            </nav>

            {/* Sidebar Footer */}
            <div className="hidden md:flex p-3 border-t border-border/60 text-[11px] text-muted-foreground items-center justify-between shrink-0 bg-muted/10">
              <span className="font-medium text-foreground/80">
                CosmicComics
              </span>
              <span className="font-mono text-[10px] px-1.5 py-0.5 rounded bg-muted text-muted-foreground">
                v3.0.0
              </span>
            </div>
          </aside>

          {/* Right Main Content Column */}
          <div className="flex-1 min-w-0 min-h-0 flex flex-col bg-background overflow-hidden">
            {/* Section Header */}
            <div className="px-6 py-4 border-b border-border/60 bg-muted/5 flex items-center justify-between shrink-0 pr-14">
              <div>
                <h2 className="text-base font-semibold text-foreground">
                  {activeItem.label}
                </h2>
                <p className="text-xs text-muted-foreground">
                  {activeSection === 'appearance' &&
                    'Choose your preferred color palette and accent scheme.'}
                  {activeSection === 'language' &&
                    'Select the display language for the user interface.'}
                  {activeSection === 'credentials' &&
                    'Configure private keys and tokens for comic and manga metadata providers.'}
                  {activeSection === 'streaming' &&
                    'Browse and read this library from a paired phone.'}
                  {activeSection === 'ai' &&
                    'Local page upscaling and smart panel detection.'}
                  {activeSection === 'privacy' &&
                    'Control telemetry and diagnostic logs collected to maintain app stability.'}
                  {activeSection === 'about' &&
                    'App information, wiki, and repository links.'}
                </p>
              </div>
            </div>

            {/* Content Pane */}
            <main className="flex-1 min-w-0 p-5 md:p-7 overflow-y-auto min-h-0 space-y-6">
              {/* SECTION: APPEARANCE */}
              {activeSection === 'appearance' && (
                <div className="space-y-6">
                  <div>
                    <h3 className="text-base font-semibold text-foreground">
                      {t('select_a_theme', 'Theme & Interface')}
                    </h3>
                    <p className="text-xs text-muted-foreground">
                      Choose your preferred color palette and accent scheme.
                    </p>
                  </div>

                  <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-2.5">
                    {themes.map((theme) => (
                      <button
                        key={theme.id}
                        onClick={() => {
                          setCurrentTheme(theme.id);
                          setTheme(theme.id);
                        }}
                        className={cn(
                          'group flex flex-col items-center gap-2 rounded-xl border-2 p-2.5 transition-all hover:border-primary/60 bg-card',
                          currentTheme === theme.id
                            ? 'border-primary'
                            : 'border-border/60 hover:bg-muted/30'
                        )}
                      >
                        <div
                          className="relative flex h-12 w-full items-center justify-center rounded-lg shadow-inner"
                          style={{ backgroundColor: theme.colors.bg }}
                        >
                          <div className="flex gap-1.5">
                            <div
                              className="h-4 w-4 rounded-full ring-1 ring-white/10"
                              style={{ backgroundColor: theme.colors.primary }}
                            />
                            <div
                              className="h-4 w-4 rounded-full ring-1 ring-white/10"
                              style={{ backgroundColor: theme.colors.accent }}
                            />
                          </div>
                          {currentTheme === theme.id && (
                            <div className="absolute inset-0 flex items-center justify-center bg-black/20 rounded-lg">
                              <Check
                                className="h-4 w-4 stroke-[3]"
                                style={{ color: theme.colors.primary }}
                              />
                            </div>
                          )}
                        </div>
                        <span className="text-xs font-medium text-foreground group-hover:text-primary transition-colors">
                          {theme.label}
                        </span>
                      </button>
                    ))}
                  </div>
                </div>
              )}

              {/* SECTION: LANGUAGE */}
              {activeSection === 'language' && (
                <div className="space-y-5">
                  <div>
                    <h3 className="text-base font-semibold text-foreground">
                      {t('select_a_language', 'Language')}
                    </h3>
                    <p className="text-xs text-muted-foreground">
                      Select the display language for the user interface.
                    </p>
                  </div>

                  <div className="max-w-xs space-y-2">
                    <Label className="text-xs">{t('select_a_language')}</Label>
                    <Select
                      value={language}
                      onValueChange={async (value) => {
                        setLanguage(value);
                        await i18next.changeLanguage(value);
                        localStorage.setItem('language', value);
                      }}
                    >
                      <SelectTrigger className="w-full">
                        <SelectValue placeholder={t('select_a_language')} />
                      </SelectTrigger>
                      <SelectContent>
                        {locales.map((lang) => (
                          <SelectItem key={lang} value={lang}>
                            {resolveLanguageNameByCode(lang)}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                </div>
              )}

              {/* SECTION: CREDENTIALS & PROVIDERS */}
              {activeSection === 'credentials' && (
                <div className="space-y-6">
                  <div className="flex items-center justify-between">
                    <div>
                      <h3 className="text-base font-semibold text-foreground">
                        {t('api_credentials', 'API Credentials')}
                      </h3>
                      <p className="text-xs text-muted-foreground">
                        Configure private keys and tokens for comic and manga
                        metadata providers.
                      </p>
                    </div>

                    <Button
                      onClick={handleSaveCredentials}
                      disabled={isSavingCreds}
                      size="sm"
                      className="gap-2 shrink-0"
                    >
                      {isSavingCreds ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Check className="h-3.5 w-3.5" />
                      )}
                      {t('save_credentials')}
                    </Button>
                  </div>

                  {credSaveStatus === 'success' && (
                    <div className="flex items-center gap-2 p-2.5 rounded-lg bg-green-500/10 text-green-500 text-xs border border-green-500/20">
                      <Check className="h-4 w-4" />
                      <span>
                        {t('saved', 'Credentials saved successfully!')}
                      </span>
                    </div>
                  )}

                  {credSaveStatus === 'error' && (
                    <div className="flex items-center gap-2 p-2.5 rounded-lg bg-destructive/10 text-destructive text-xs border border-destructive/20">
                      <span>
                        {t('save_failed', 'Failed to save credentials')}
                      </span>
                    </div>
                  )}

                  <div className="space-y-4">
                    {Object.entries(credsByProvider).map(([provider, defs]) => (
                      <div
                        key={provider}
                        className="space-y-3 rounded-xl border border-border/80 p-4 bg-card shadow-2xs"
                      >
                        <div className="flex items-center gap-2">
                          <p className="text-sm font-semibold text-foreground">
                            {provider}
                          </p>
                        </div>
                        <div className="grid gap-3 sm:grid-cols-2">
                          {defs.map((def) => (
                            <div key={def.key} className="space-y-1">
                              <Label
                                htmlFor={`cred-${def.key}`}
                                className="text-xs text-muted-foreground"
                              >
                                {def.label}
                              </Label>
                              <div className="relative">
                                <Input
                                  id={`cred-${def.key}`}
                                  type={
                                    def.is_secret && !revealedFields[def.key]
                                      ? 'password'
                                      : 'text'
                                  }
                                  placeholder={def.description}
                                  value={credValues[def.key] ?? ''}
                                  onChange={(e) =>
                                    handleCredChange(def.key, e.target.value)
                                  }
                                  className={cn(
                                    'pr-10 font-mono text-xs',
                                    def.is_secret && 'tracking-widest'
                                  )}
                                />
                                {def.is_secret && (
                                  <button
                                    type="button"
                                    onClick={() => handleToggleReveal(def.key)}
                                    className="absolute right-2.5 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground transition-colors"
                                    tabIndex={-1}
                                  >
                                    {revealedFields[def.key] ? (
                                      <EyeOff className="h-3.5 w-3.5" />
                                    ) : (
                                      <Eye className="h-3.5 w-3.5" />
                                    )}
                                  </button>
                                )}
                              </div>
                            </div>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>

                  {!IS_WEB && (
                    <div className="space-y-3 rounded-xl border border-border/80 p-4 bg-card shadow-2xs">
                      <div className="flex items-center gap-2">
                        <Cloud className="h-4 w-4 text-muted-foreground" />
                        <p className="text-sm font-semibold text-foreground">
                          Confero sync
                        </p>
                      </div>
                      <p className="text-xs text-muted-foreground">
                        Paste the connection token from Confero above (Account,
                        Security, Sync apps), save, then test the connection or
                        sync your library.
                      </p>
                      <div className="flex items-center gap-2 flex-wrap">
                        <Button
                          variant="outline"
                          size="sm"
                          className="gap-2"
                          onClick={handleTestConfero}
                          disabled={
                            conferoStatus === 'testing' ||
                            conferoStatus === 'syncing'
                          }
                        >
                          {conferoStatus === 'testing' ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <CheckCircle2 className="h-3.5 w-3.5" />
                          )}
                          Test connection
                        </Button>
                        <Button
                          size="sm"
                          className="gap-2"
                          onClick={handleConferoSync}
                          disabled={
                            conferoStatus === 'testing' ||
                            conferoStatus === 'syncing'
                          }
                        >
                          {conferoStatus === 'syncing' ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <RefreshCw className="h-3.5 w-3.5" />
                          )}
                          Sync now
                        </Button>
                      </div>
                      {conferoStatus === 'ok' && conferoMsg && (
                        <p className="flex items-center gap-1.5 text-xs text-green-500">
                          <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
                          {conferoMsg}
                        </p>
                      )}
                      {conferoStatus === 'error' && conferoMsg && (
                        <p className="flex items-center gap-1.5 text-xs text-destructive">
                          <XCircle className="h-3.5 w-3.5 shrink-0" />
                          {conferoMsg}
                        </p>
                      )}
                    </div>
                  )}
                </div>
              )}

              {/* SECTION: STREAMING SERVER */}
              {activeSection === 'streaming' && (
                <div className="space-y-6">
                  <div>
                    <h3 className="text-base font-semibold text-foreground">
                      Desktop Host for Mobile App
                    </h3>
                    <p className="text-xs text-muted-foreground">
                      Let a paired phone browse and read local books from this
                      computer over your Wi-Fi network. Pair in Device Sync
                      first.
                    </p>
                  </div>

                  {/* Server Status Card */}
                  <div
                    className={cn(
                      'p-4 rounded-xl border flex items-center justify-between transition-colors',
                      serverRunning
                        ? 'bg-sky-500/10 border-sky-500/30'
                        : 'bg-muted/30 border-border'
                    )}
                  >
                    <div className="flex items-center gap-3">
                      <span className="relative flex h-3 w-3">
                        {serverRunning && (
                          <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-sky-400 opacity-75"></span>
                        )}
                        <span
                          className={cn(
                            'relative inline-flex rounded-full h-3 w-3',
                            serverRunning ? 'bg-sky-500' : 'bg-muted-foreground'
                          )}
                        ></span>
                      </span>
                      <div>
                        <p className="font-semibold text-sm">
                          {serverRunning
                            ? 'Desktop Host Active'
                            : 'Desktop Host Inactive'}
                        </p>
                        <p className="text-xs text-muted-foreground">
                          {serverRunning
                            ? `Available to paired devices on cc-sync port ${serverPort}`
                            : 'Start the host to connect from your phone or tablet'}
                        </p>
                      </div>
                    </div>

                    <Button
                      onClick={toggleStreamingServer}
                      disabled={serverLoading}
                      variant={serverRunning ? 'destructive' : 'default'}
                      size="sm"
                      className="gap-2"
                    >
                      {serverRunning ? 'Stop Host' : 'Start Host'}
                    </Button>
                  </div>

                  {/* Mobile App Connection Addresses */}
                  {serverRunning && serverAddrs.length > 0 && (
                    <div className="space-y-3">
                      <Label className="text-xs font-semibold text-muted-foreground flex items-center gap-1.5">
                        CosmicComics Mobile App Connection Addresses:
                      </Label>
                      <div className="space-y-2">
                        {serverAddrs.map((url) => (
                          <div
                            key={url}
                            className="flex items-center justify-between p-2.5 rounded-lg bg-card border text-xs font-mono"
                          >
                            <span className="text-sky-500 font-medium truncate mr-2">
                              {url}
                            </span>
                            <Button
                              variant="ghost"
                              size="sm"
                              className="shrink-0"
                              onClick={() => {
                                navigator.clipboard.writeText(url);
                                setCopiedUrl(url);
                                setTimeout(() => setCopiedUrl(null), 2000);
                              }}
                              title="Copy Host Address"
                            >
                              {copiedUrl === url ? 'Copied' : 'Copy'}
                            </Button>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {/* Mobile Connection Guide */}
                  <div className="p-4 rounded-xl border bg-muted/20 text-xs text-muted-foreground space-y-2.5">
                    <p className="font-semibold text-foreground flex items-center gap-1.5">
                      How to connect with the official CosmicComics mobile app:
                    </p>
                    <div className="space-y-2 pl-1">
                      <div className="flex items-start gap-2">
                        <span className="font-semibold text-foreground shrink-0">
                          1.
                        </span>
                        <span>
                          Ensure your phone or tablet is connected to the same
                          Wi-Fi network as this desktop.
                        </span>
                      </div>
                      <div className="flex items-start gap-2">
                        <span className="font-semibold text-foreground shrink-0">
                          2.
                        </span>
                        <span>
                          Open Device Sync on your phone and pair with this
                          desktop. If discovery fails, enter an address above.
                        </span>
                      </div>
                      <div className="flex items-start gap-2">
                        <span className="font-semibold text-foreground shrink-0">
                          3.
                        </span>
                        <span className="flex items-center gap-1">
                          Open Home on the phone and select this desktop under
                          Library source to browse and read its books.
                        </span>
                      </div>
                    </div>
                  </div>
                </div>
              )}

              {/* SECTION: AI MODELS & MANAGEMENT */}
              {activeSection === 'ai' && (
                <div className="space-y-6">
                  <div>
                    <h3 className="text-base font-semibold text-foreground">
                      Local AI Models & Super-Resolution
                    </h3>
                    <p className="text-xs text-muted-foreground">
                      Manage local models for page upscaling and comic panel
                      detection.
                    </p>
                  </div>

                  {/* Hardware Engine Banner */}
                  <div className="p-3.5 rounded-xl border bg-muted/30 flex items-center justify-between text-xs">
                    <div className="flex items-center gap-2.5">
                      <div className="h-2.5 w-2.5 rounded-full bg-primary" />
                      <div>
                        <span className="font-semibold text-foreground block">
                          Compute support: {aiStatus?.hardware ?? 'Detecting'}
                        </span>
                        <span className="text-muted-foreground text-[11px]">
                          Runtime backend: Candle ONNX Engine
                        </span>
                      </div>
                    </div>
                    <span className="text-[11px] font-mono px-2 py-0.5 rounded bg-muted text-muted-foreground">
                      Local
                    </span>
                  </div>

                  {/* 1. Panel Detection Model Card */}
                  <div className="p-4 rounded-xl border border-border/80 bg-card space-y-4 shadow-2xs">
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-2.5">
                        <div className="h-9 w-9 rounded-lg bg-primary/10 text-primary flex items-center justify-center shrink-0">
                          <BrainCircuit className="h-5 w-5" />
                        </div>
                        <div>
                          <p className="text-sm font-semibold text-foreground">
                            Smart Panel Detection Model (YOLO)
                          </p>
                          <p className="text-xs text-muted-foreground">
                            Detects, segments, and sequences comic panels
                            automatically for smart-zoom guided reading.
                          </p>
                        </div>
                      </div>

                      {panelModelExists ? (
                        <div className="flex items-center gap-1.5 text-xs text-emerald-500 font-medium bg-emerald-500/10 px-2.5 py-1 rounded-full border border-emerald-500/20 shrink-0">
                          <CheckCircle2 className="h-3.5 w-3.5" />
                          <span>
                            {aiStatus?.panel_model.size_bytes
                              ? `Installed (${formatBytes(aiStatus.panel_model.size_bytes)})`
                              : 'Installed'}
                          </span>
                        </div>
                      ) : (
                        <Button
                          onClick={() => setShowPanelDownloadModal(true)}
                          size="sm"
                          className="gap-1.5 shrink-0"
                        >
                          <Download className="h-3.5 w-3.5" />
                          Download Model
                        </Button>
                      )}
                    </div>

                    {/* Actions & Settings for Panel Model */}
                    <div className="pt-3 border-t space-y-3">
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
                        <p className="text-xs text-muted-foreground">
                          Reading direction follows the reader controls.
                        </p>

                        {panelModelExists && (
                          <div className="flex items-end justify-end gap-2">
                            <Button
                              variant="outline"
                              size="sm"
                              onClick={() => setShowPanelDownloadModal(true)}
                              className="h-8 text-xs gap-1"
                            >
                              <Download className="h-3 w-3" />
                              Re-download
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={handleDeletePanelModel}
                              className="h-8 text-xs gap-1 text-destructive hover:text-destructive hover:bg-destructive/10"
                            >
                              <Trash2 className="h-3 w-3" />
                              Delete
                            </Button>
                          </div>
                        )}
                      </div>
                    </div>
                  </div>

                  {/* 2. 4K Upscaler Model Card */}
                  <div className="p-4 rounded-xl border border-border/80 bg-card space-y-4 shadow-2xs">
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-2.5">
                        <div className="h-9 w-9 rounded-lg bg-amber-500/10 text-amber-500 flex items-center justify-center shrink-0">
                          <Sparkles className="h-5 w-5" />
                        </div>
                        <div>
                          <p className="text-sm font-semibold text-foreground">
                            Real-ESRGAN page upscaling model
                          </p>
                          <p className="text-xs text-muted-foreground">
                            Adds detail to low resolution scans and manga pages
                            using a local model.
                          </p>
                        </div>
                      </div>

                      {upscalerModelExists ? (
                        <div className="flex items-center gap-1.5 text-xs text-emerald-500 font-medium bg-emerald-500/10 px-2.5 py-1 rounded-full border border-emerald-500/20 shrink-0">
                          <CheckCircle2 className="h-3.5 w-3.5" />
                          <span>
                            {aiStatus?.upscaler_model.size_bytes
                              ? `Installed (${formatBytes(aiStatus.upscaler_model.size_bytes)})`
                              : 'Installed'}
                          </span>
                        </div>
                      ) : (
                        <Button
                          onClick={() => setShowUpscalerDownloadModal(true)}
                          size="sm"
                          className="gap-1.5 bg-amber-500 hover:bg-amber-600 text-white shrink-0"
                        >
                          <Download className="h-3.5 w-3.5" />
                          Download Model
                        </Button>
                      )}
                    </div>

                    {/* Actions & Settings for Upscaler */}
                    <div className="pt-3 border-t space-y-3">
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
                        <div className="space-y-1">
                          <Label className="text-[11px] text-muted-foreground">
                            Upscaling Factor Target
                          </Label>
                          <Select
                            value={upscaleFactor}
                            onValueChange={(val) => {
                              setUpscaleFactor(val);
                              localStorage.setItem(
                                'cosmic_upscale_factor',
                                val
                              );
                            }}
                          >
                            <SelectTrigger className="h-8 text-xs">
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              <SelectItem value="2x">2x Resolution</SelectItem>
                              <SelectItem value="4x">4× resolution</SelectItem>
                            </SelectContent>
                          </Select>
                        </div>

                        <p className="text-xs text-muted-foreground">
                          The model produces 4× detail; 2× uses a high-quality
                          downsample.
                        </p>
                      </div>

                      <div className="pt-2 flex items-center justify-between text-xs text-muted-foreground">
                        <div className="flex items-center gap-1.5">
                          <span>Upscaled Page Disk Cache:</span>
                          <span className="font-mono font-medium text-foreground">
                            {formatBytes(aiStatus?.upscale_cache_bytes ?? 0)}
                          </span>
                        </div>

                        <div className="flex items-center gap-2">
                          <Button
                            variant="ghost"
                            size="sm"
                            onClick={handleClearUpscaleCache}
                            className="gap-1.5 text-xs h-8"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                            {cacheClearStatus === 'cleared'
                              ? 'Cache Cleared!'
                              : 'Clear Cache'}
                          </Button>

                          {upscalerModelExists && (
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={handleDeleteUpscalerModel}
                              className="h-8 text-xs gap-1 text-destructive hover:text-destructive hover:bg-destructive/10"
                            >
                              <Trash2 className="h-3 w-3" />
                              Delete Model
                            </Button>
                          )}
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              )}

              {/* SECTION: TRACKING */}
              {activeSection === 'tracking' && <TrackerPanel api={tracker} />}

              {/* SECTION: BACKUPS & DUPLICATES */}
              {activeSection === 'care' && (
                <div className="space-y-8">
                  <BackupPanel api={care} local />
                  <DuplicatesPanel api={care} />
                </div>
              )}

              {/* SECTION: PRIVACY & TELEMETRY */}
              {activeSection === 'privacy' && (
                <div className="space-y-6">
                  <div>
                    <h3 className="text-base font-semibold text-foreground">
                      Privacy & Diagnostics
                    </h3>
                    <p className="text-xs text-muted-foreground">
                      Control telemetry and diagnostic logs collected to
                      maintain app stability.
                    </p>
                  </div>

                  <div className="space-y-4">
                    {(['usage', 'errors'] as const).map((key) => (
                      <div
                        key={key}
                        className="flex items-start justify-between gap-4 p-4 rounded-xl border bg-card"
                      >
                        <div className="space-y-1">
                          <Label
                            htmlFor={`analytics-${key}`}
                            className="text-sm font-medium"
                          >
                            {t(`analytics_${key}`)}
                          </Label>
                          <p className="text-xs text-muted-foreground">
                            {t(`analytics_${key}_description`)}
                          </p>
                        </div>
                        <Switch
                          id={`analytics-${key}`}
                          checked={analytics[key]}
                          onCheckedChange={(value) =>
                            changeAnalytics({ [key]: value })
                          }
                        />
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* SECTION: ABOUT */}
              {activeSection === 'about' && (
                <div className="space-y-6">
                  <div className="flex items-center gap-4 p-4 rounded-xl border bg-card">
                    <img
                      src="Images/Logo.png"
                      alt="Cosmic Comics"
                      className="h-16 w-16 aspect-square object-contain"
                    />
                    <div>
                      <h4 className="text-base font-bold text-foreground">
                        CosmicComics
                      </h4>
                      <p className="text-xs text-muted-foreground">
                        Version 3.0.0
                      </p>
                      <p className="text-xs text-muted-foreground mt-1">
                        High-performance comic, manga, and graphic novel reader
                        with local AI super-resolution and streaming.
                      </p>
                    </div>
                  </div>

                  <div className="flex gap-2">
                    <Button
                      variant="outline"
                      size="sm"
                      className="gap-1.5"
                      onClick={() =>
                        openUrl('https://github.com/Nytuo/CosmicComics')
                      }
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                      GitHub Repository
                    </Button>
                    <Button
                      variant="outline"
                      size="sm"
                      className="gap-1.5"
                      onClick={() =>
                        openUrl('https://github.com/Nytuo/CosmicComics/wiki')
                      }
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                      Wiki & Documentation
                    </Button>
                  </div>
                </div>
              )}
            </main>

            {/* Content Footer */}
            <div className="px-6 py-3 border-t border-border/60 bg-muted/10 flex justify-end items-center shrink-0">
              <Button onClick={onClose} size="sm" className="px-5">
                {t('close', 'Done')}
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}
