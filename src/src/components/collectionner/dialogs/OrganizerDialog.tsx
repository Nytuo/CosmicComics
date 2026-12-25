import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Progress } from '@/components/ui/progress';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';

interface ParsedFilename {
  raw: string;
  series: string;
  volume?: string;
  issue?: string;
  year?: number;
  is_manga: boolean;
  title?: string;
}

interface ComicInfoXml {
  title?: string;
  series?: string;
  number?: string;
  volume?: string;
  summary?: string;
  year?: number;
  publisher?: string;
  genre?: string;
}

interface OrganizePlanItem {
  original_path: string;
  proposed_path: string;
  relative_target: string;
  parsed: ParsedFilename;
  metadata: ComicInfoXml;
  confidence: number;
  scraper_source: string;
  status: string;
}

interface OrganizeOptions {
  source_root: string;
  make_backup_copy: boolean;
  backup_destination?: string | null;
  copy_instead_of_move: boolean;
  naming_pattern: string;
  write_comic_info: boolean;
}

interface OrganizerDialogProps {
  open: boolean;
  onClose: () => void;
  onComplete?: () => void;
}

export default function OrganizerDialog({
  open,
  onClose,
  onComplete,
}: OrganizerDialogProps) {
  const [step, setStep] = useState<
    'config' | 'scanning' | 'review' | 'applying' | 'done'
  >('config');
  const [folderPath, setFolderPath] = useState('');
  const [pattern, setPattern] = useState(
    '{series}/{volume_dir}/{series} - V{volume} #{issue}'
  );
  const [useAniList, setUseAniList] = useState(true);
  const [useMetron, setUseMetron] = useState(true);
  const [useComicVine, setUseComicVine] = useState(true);
  const [hasMetronKey, setHasMetronKey] = useState(false);
  const [hasComicVineKey, setHasComicVineKey] = useState(false);
  const [makeBackup, setMakeBackup] = useState(true);
  const [copyInsteadOfMove, setCopyInsteadOfMove] = useState(true);
  const [writeComicInfo, setWriteComicInfo] = useState(true);

  // Scan & apply progress
  const [scanProgress, setScanProgress] = useState({
    current: 0,
    total: 0,
    file: '',
  });
  const [applyProgress, setApplyProgress] = useState({
    current: 0,
    total: 0,
    file: '',
  });
  const [planItems, setPlanItems] = useState<OrganizePlanItem[]>([]);
  const [resultSummary, setResultSummary] = useState<{
    processed: number;
    success: number;
    failures: { path: string; error: string }[];
    backup_path: string | null;
    manifest_path: string | null;
  } | null>(null);
  const [errorMsg, setErrorMsg] = useState('');

  useEffect(() => {
    const unlistenScan = listen<{
      current: number;
      total: number;
      file: string;
    }>('organizer-scan-progress', (e) => setScanProgress(e.payload));

    const unlistenApply = listen<{
      current: number;
      total: number;
      file: string;
    }>('organizer-apply-progress', (e) => setApplyProgress(e.payload));

    return () => {
      unlistenScan.then((fn) => fn());
      unlistenApply.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    if (!open) return;
    invoke<Record<string, string>>('get_api_credentials')
      .then((credentials) => {
        setHasMetronKey(
          Boolean(credentials.metron_api_key || credentials.metron_username)
        );
        setHasComicVineKey(Boolean(credentials.comicvine_api_key));
      })
      .catch(() => {
        setHasMetronKey(false);
        setHasComicVineKey(false);
      });
  }, [open]);

  async function handleBrowseFolder() {
    try {
      const selected = await openDialog({
        directory: true,
        multiple: false,
        title: 'Select Comic / Manga Library Folder',
      });
      if (typeof selected === 'string') {
        setFolderPath(selected);
      }
    } catch (e) {
      console.error(e);
    }
  }

  async function handleStartScan() {
    if (!folderPath) {
      setErrorMsg('Please select a folder to organize.');
      return;
    }

    setErrorMsg('');
    setStep('scanning');
    setScanProgress({ current: 0, total: 0, file: 'Scanning directory...' });

    try {
      const items = await invoke<OrganizePlanItem[]>('organizer_scan_folder', {
        folderPath,
        namingPattern: pattern,
        scrapers: {
          use_anilist: useAniList,
          use_metron: useMetron && hasMetronKey,
          use_comicvine: useComicVine && hasComicVineKey,
        },
      });

      setPlanItems(items);
      setStep('review');
    } catch (err) {
      setErrorMsg(String(err));
      setStep('config');
    }
  }

  async function handleApply() {
    setStep('applying');
    setApplyProgress({ current: 0, total: planItems.length, file: '' });

    const options: OrganizeOptions = {
      source_root: folderPath,
      make_backup_copy: makeBackup,
      backup_destination: null,
      copy_instead_of_move: copyInsteadOfMove,
      naming_pattern: pattern,
      write_comic_info: writeComicInfo,
    };

    try {
      const res = await invoke<{
        processed: number;
        success: number;
        failures: { path: string; error: string }[];
        backup_path: string | null;
        manifest_path: string | null;
      }>('organizer_apply', {
        items: planItems,
        options,
      });

      setResultSummary(res);
      setStep('done');
      if (onComplete) onComplete();
    } catch (err) {
      setErrorMsg(String(err));
      setStep('review');
    }
  }

  return (
    <Dialog open={open} onOpenChange={(val) => !val && onClose()}>
      <DialogContent className="w-[calc(100vw-1rem)] sm:w-[92vw] lg:w-[960px] max-w-[1080px] max-h-[85dvh] overflow-y-auto">
        <DialogHeader>
          <div className="flex items-center gap-2">
            <DialogTitle>Automated Library Organizer & Tagger</DialogTitle>
          </div>
          <DialogDescription>
            Preview file paths and metadata before applying changes to your
            library.
          </DialogDescription>
        </DialogHeader>

        {errorMsg && (
          <div className="flex items-center gap-2 p-3 rounded-lg bg-destructive/10 text-destructive text-sm border border-destructive/20">
            <span>{errorMsg}</span>
          </div>
        )}

        {/* STEP 1: CONFIGURATION */}
        {step === 'config' && (
          <div className="space-y-5 pt-2">
            {/* Folder selection */}
            <div className="space-y-2">
              <Label className="text-xs font-semibold">
                Library Folder to Organize:
              </Label>
              <div className="flex gap-2">
                <Input
                  value={folderPath}
                  onChange={(e) => setFolderPath(e.target.value)}
                  placeholder="/Users/name/Comics or /path/to/manga"
                  className="text-sm font-mono"
                />
                <Button
                  variant="outline"
                  onClick={handleBrowseFolder}
                  className="gap-1.5 shrink-0"
                >
                  Browse
                </Button>
              </div>
            </div>

            {/* Scraper sources */}
            <div className="space-y-2">
              <Label className="text-xs font-semibold">
                Active Metadata Scrapers:
              </Label>
              <div className="grid grid-cols-3 gap-3">
                <div className="flex items-center gap-2 p-2.5 rounded-lg border bg-card">
                  <Checkbox
                    id="scraper-anilist"
                    checked={useAniList}
                    onCheckedChange={(c) => setUseAniList(!!c)}
                  />
                  <Label
                    htmlFor="scraper-anilist"
                    className="text-xs cursor-pointer"
                  >
                    <span className="font-semibold block">AniList</span>
                    <span className="text-[10px] text-muted-foreground">
                      Manga & Webtoons
                    </span>
                  </Label>
                </div>

                <div className="flex items-center gap-2 p-2.5 rounded-lg border bg-card">
                  <Checkbox
                    id="scraper-metron"
                    checked={useMetron && hasMetronKey}
                    disabled={!hasMetronKey}
                    onCheckedChange={(c) => setUseMetron(!!c)}
                  />
                  <Label
                    htmlFor="scraper-metron"
                    className="text-xs cursor-pointer"
                  >
                    <span className="font-semibold block">Metron</span>
                    <span className="text-[10px] text-muted-foreground">
                      {hasMetronKey
                        ? 'Western comics'
                        : 'Add credentials in Settings'}
                    </span>
                  </Label>
                </div>

                <div className="flex items-center gap-2 p-2.5 rounded-lg border bg-card">
                  <Checkbox
                    id="scraper-comicvine"
                    checked={useComicVine && hasComicVineKey}
                    disabled={!hasComicVineKey}
                    onCheckedChange={(c) => setUseComicVine(!!c)}
                  />
                  <Label
                    htmlFor="scraper-comicvine"
                    className="text-xs cursor-pointer"
                  >
                    <span className="font-semibold block">ComicVine</span>
                    <span className="text-[10px] text-muted-foreground">
                      {hasComicVineKey
                        ? 'Comics & volumes'
                        : 'Add API key in Settings'}
                    </span>
                  </Label>
                </div>
              </div>
            </div>

            {/* Folder Structure Pattern */}
            <div className="space-y-2">
              <Label className="text-xs font-semibold">
                Folder & Filename Pattern:
              </Label>
              <Select value={pattern} onValueChange={setPattern}>
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="{series}/{volume_dir}/{series} - V{volume} #{issue}">
                    Series/Volume 1/Series - V1 #01 (Standard)
                  </SelectItem>
                  <SelectItem value="{series}/#{issue} - {title}">
                    Series/#01 - Title
                  </SelectItem>
                  <SelectItem value="{series}/{series} #{issue}">
                    Series/Series #01
                  </SelectItem>
                </SelectContent>
              </Select>
            </div>

            {/* Safety & Backup Guarantees */}
            <div className="p-3.5 rounded-xl border bg-muted/30 space-y-3">
              <div className="flex items-center gap-2 text-xs font-semibold text-emerald-600 dark:text-emerald-400">
                <span>File protection</span>
              </div>

              <div className="space-y-2 text-xs">
                <div className="flex items-center gap-2">
                  <Checkbox
                    id="opt-backup"
                    checked={makeBackup}
                    disabled={!copyInsteadOfMove}
                    onCheckedChange={(c) => setMakeBackup(!!c)}
                  />
                  <Label htmlFor="opt-backup" className="cursor-pointer">
                    <span className="font-medium">
                      Make full library backup copy first
                    </span>{' '}
                    (Recommended)
                  </Label>
                </div>

                <div className="flex items-center gap-2">
                  <Checkbox
                    id="opt-copy"
                    checked={copyInsteadOfMove}
                    onCheckedChange={(c) => {
                      setCopyInsteadOfMove(!!c);
                      if (!c) setMakeBackup(true);
                    }}
                  />
                  <Label htmlFor="opt-copy" className="cursor-pointer">
                    <span className="font-medium">
                      Copy files instead of moving
                    </span>{' '}
                    (original archives remain unchanged)
                  </Label>
                </div>

                <div className="flex items-center gap-2">
                  <Checkbox
                    id="opt-xml"
                    checked={writeComicInfo}
                    onCheckedChange={(c) => setWriteComicInfo(!!c)}
                  />
                  <Label htmlFor="opt-xml" className="cursor-pointer">
                    <span className="font-medium">
                      Write ComicInfo.xml metadata inside archives
                    </span>
                  </Label>
                </div>
              </div>
            </div>

            <Button onClick={handleStartScan} className="w-full gap-2">
              Run Dry-Run Preview Scan
            </Button>
          </div>
        )}

        {/* STEP 2: SCANNING */}
        {step === 'scanning' && (
          <div className="py-8 flex flex-col items-center justify-center space-y-4">
            <div className="text-center space-y-1">
              <p className="font-semibold text-sm">
                Scanning files & matching metadata…
              </p>
              <p className="text-xs text-muted-foreground truncate max-w-sm">
                {scanProgress.file}
              </p>
              {scanProgress.total > 0 && (
                <p className="text-xs text-muted-foreground">
                  {scanProgress.current} / {scanProgress.total} files
                </p>
              )}
            </div>
            {scanProgress.total > 0 && (
              <Progress
                value={(scanProgress.current / scanProgress.total) * 100}
                className="w-64 h-2"
              />
            )}
          </div>
        )}

        {/* STEP 3: REVIEW CANDIDATES */}
        {step === 'review' && (
          <div className="space-y-4 pt-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold text-muted-foreground">
                Matched {planItems.length} files for organization:
              </span>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setStep('config')}
                className="text-xs"
              >
                Back to Settings
              </Button>
            </div>

            <div className="max-h-72 overflow-y-auto space-y-2 border rounded-lg p-2 bg-muted/10">
              {planItems.map((item, idx) => (
                <div
                  key={idx}
                  className="p-2.5 rounded border bg-card text-xs space-y-1.5"
                >
                  <div className="flex items-center justify-between">
                    <span className="font-semibold truncate max-w-[320px] text-foreground">
                      {item.metadata.series || item.parsed.series}
                      {item.metadata.number ? ` #${item.metadata.number}` : ''}
                      {item.metadata.volume
                        ? ` (Vol. ${item.metadata.volume})`
                        : ''}
                    </span>
                    <span className="px-2 py-0.5 rounded-full text-[10px] bg-primary/10 text-primary font-medium">
                      {item.scraper_source} ({Math.round(item.confidence * 100)}
                      %)
                    </span>
                  </div>

                  <div className="flex items-center gap-1.5 text-muted-foreground text-[11px] font-mono truncate">
                    <span
                      className="truncate max-w-[200px]"
                      title={item.original_path}
                    >
                      {item.original_path.split('/').pop()}
                    </span>

                    <span
                      className="text-foreground truncate"
                      title={item.relative_target}
                    >
                      {item.relative_target}
                    </span>
                  </div>
                </div>
              ))}
            </div>

            <div className="flex gap-2">
              <Button
                variant="outline"
                onClick={() => setStep('config')}
                className="flex-1"
              >
                Cancel
              </Button>
              <Button
                onClick={handleApply}
                disabled={planItems.length === 0}
                className="flex-1 gap-2"
              >
                Apply Reorganization & Tagging ({planItems.length})
              </Button>
            </div>
          </div>
        )}

        {/* STEP 4: APPLYING */}
        {step === 'applying' && (
          <div className="py-8 flex flex-col items-center justify-center space-y-4">
            <div className="text-center space-y-1">
              <p className="font-semibold text-sm">
                Applying metadata & organizing files…
              </p>
              <p className="text-xs text-muted-foreground truncate max-w-sm">
                {applyProgress.file}
              </p>
              {applyProgress.total > 0 && (
                <p className="text-xs text-muted-foreground">
                  {applyProgress.current} / {applyProgress.total}
                </p>
              )}
            </div>
            {applyProgress.total > 0 && (
              <Progress
                value={(applyProgress.current / applyProgress.total) * 100}
                className="w-64 h-2"
              />
            )}
          </div>
        )}

        {/* STEP 5: DONE */}
        {step === 'done' && resultSummary && (
          <div className="py-4 space-y-4 text-center">
            <div className="space-y-1">
              <h3 className="font-bold text-base">Organization finished</h3>
              <p className="text-xs text-muted-foreground">
                Successfully processed {resultSummary.success} of{' '}
                {resultSummary.processed} files.
              </p>
            </div>

            {resultSummary.failures?.length > 0 && (
              <div className="max-h-40 overflow-y-auto rounded-md border border-destructive/30 bg-destructive/5 p-3 text-left text-xs">
                <p className="font-medium text-destructive">
                  Files needing attention
                </p>
                {resultSummary.failures.map((failure) => (
                  <p key={failure.path} className="mt-1 break-all">
                    {failure.path}: {failure.error}
                  </p>
                ))}
              </div>
            )}

            <div className="p-3.5 rounded-xl border bg-muted/30 text-xs text-left space-y-2">
              {resultSummary.backup_path && (
                <div>
                  <span className="font-semibold block text-emerald-600 dark:text-emerald-400">
                    Safe Backup Created At:
                  </span>
                  <span className="font-mono text-[11px] break-all">
                    {resultSummary.backup_path}
                  </span>
                </div>
              )}
              {resultSummary.manifest_path && (
                <div>
                  <span className="font-semibold block text-muted-foreground">
                    Rollback Manifest Log:
                  </span>
                  <span className="font-mono text-[11px] break-all">
                    {resultSummary.manifest_path}
                  </span>
                </div>
              )}
            </div>

            <Button onClick={onClose} className="w-full">
              Close
            </Button>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
