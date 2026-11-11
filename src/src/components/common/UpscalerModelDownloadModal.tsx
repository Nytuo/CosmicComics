import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Progress } from '@/components/ui/progress';
import { Button } from '@/components/ui/button';
import {
  AlertCircle,
  Sparkles,
  CheckCircle2,
  Download,
} from 'lucide-react';

const UPSCALER_DOWNLOAD_URL =
  'https://huggingface.co/deepghs/imgutils-models/resolve/main/real_esrgan/RealESRGAN_x4plus_anime_6B.onnx';

type Phase = 'idle' | 'downloading' | 'done' | 'error';

interface ProgressPayload {
  downloaded: number;
  total: number;
  percentage: number;
}

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B';
  const k = 1024;
  const sizes = ['B', 'KB', 'MB', 'GB'];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return `${parseFloat((bytes / Math.pow(k, i)).toFixed(1))} ${sizes[i]}`;
}

interface UpscalerModelDownloadModalProps {
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  onDownloaded?: () => void;
}

export default function UpscalerModelDownloadModal({
  open: controlledOpen,
  onOpenChange,
  onDownloaded,
}: UpscalerModelDownloadModalProps = {}) {
  const [internalOpen, setInternalOpen] = useState(false);
  const open = controlledOpen !== undefined ? controlledOpen : internalOpen;
  const setOpen = onOpenChange || setInternalOpen;

  const [phase, setPhase] = useState<Phase>('idle');
  const [progress, setProgress] = useState(0);
  const [downloaded, setDownloaded] = useState(0);
  const [total, setTotal] = useState(0);
  const [errorMsg, setErrorMsg] = useState('');

  useEffect(() => {
    const unlistenPromise = listen<ProgressPayload>(
      'upscaler-download-progress',
      (event) => {
        const { downloaded, total, percentage } = event.payload;
        setDownloaded(downloaded);
        setTotal(total);
        setProgress(percentage);
      }
    );

    return () => {
      unlistenPromise.then((fn) => fn());
    };
  }, []);

  async function handleDownload() {
    setPhase('downloading');
    setProgress(0);
    setErrorMsg('');

    try {
      await invoke('download_upscaler_model', { url: UPSCALER_DOWNLOAD_URL });
      setPhase('done');
      if (onDownloaded) onDownloaded();
      setTimeout(() => {
        setOpen(false);
      }, 1200);
    } catch (err) {
      setErrorMsg(String(err));
      setPhase('error');
    }
  }

  const isDone = phase === 'done';
  const isDownloading = phase === 'downloading';
  const isError = phase === 'error';

  return (
    <Dialog
      adaptive={false}
      open={open}
      onOpenChange={(next) => {
        if (!isDownloading) setOpen(next);
      }}
    >
      <DialogContent
        showCloseButton={!isDownloading}
        onEscapeKeyDown={(e) => {
          if (isDownloading) e.preventDefault();
        }}
        onPointerDownOutside={(e) => {
          if (isDownloading) e.preventDefault();
        }}
        className="max-w-md"
      >
        <DialogHeader>
          <div className="flex items-center gap-2">
            <Sparkles className="text-amber-400 size-5 shrink-0" />
            <DialogTitle>AI page upscaling model</DialogTitle>
          </div>
          <DialogDescription>
            Install and verify the Real-ESRGAN model for optional page upscaling.
          </DialogDescription>
        </DialogHeader>

        <div className="flex flex-col gap-4 pt-2">
          {phase === 'idle' && (
            <Button onClick={handleDownload} className="w-full gap-2">
              <Download className="size-4" />
              Download Upscaler Model (Real-ESRGAN)
            </Button>
          )}

          {isDownloading && (
            <div className="flex flex-col gap-3">
              <div className="flex justify-between text-sm">
                <span className="text-muted-foreground">Downloading and verifying model…</span>
                <span className="tabular-nums font-medium">{progress}%</span>
              </div>
              <Progress value={progress} className="h-3" />
              {total > 0 && (
                <p className="text-muted-foreground text-right text-xs tabular-nums">
                  {formatBytes(downloaded)} / {formatBytes(total)}
                </p>
              )}
            </div>
          )}

          {isError && (
            <div className="flex flex-col gap-3">
              <div className="flex items-start gap-2 text-destructive text-sm">
                <AlertCircle className="size-4 shrink-0 mt-0.5" />
                <span className="break-all">{errorMsg}</span>
              </div>
              <Button variant="outline" onClick={handleDownload} className="w-full gap-2">
                <Download className="size-4" />
                Retry Download
              </Button>
            </div>
          )}

          {isDone && (
            <div className="flex items-center gap-2 text-green-600 dark:text-green-400 text-sm font-medium justify-center py-2">
              <CheckCircle2 className="size-5 shrink-0" />
              <span>Model ready. Turn on upscaling in the reader.</span>
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
