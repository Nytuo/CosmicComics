import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';

interface StreamingServerStatus {
  running: boolean;
  port: number;
  lan_addresses: string[];
}

export default function StreamingServerDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const [status, setStatus] = useState<StreamingServerStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    if (!open) return;
    let active = true;
    invoke<StreamingServerStatus>('streaming_server_status')
      .then((value) => {
        if (active) setStatus(value);
      })
      .catch((reason) => {
        if (active) setError(String(reason));
      });
    return () => {
      active = false;
    };
  }, [open]);

  async function toggle() {
    setBusy(true);
    setError('');
    try {
      if (status?.running) {
        await invoke('streaming_server_stop');
        setStatus(
          await invoke<StreamingServerStatus>('streaming_server_status')
        );
      } else {
        setStatus(
          await invoke<StreamingServerStatus>('streaming_server_start')
        );
      }
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={(value) => !value && onClose()}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            Desktop library streaming
          </DialogTitle>
          <DialogDescription>
            Read this computer’s local books on a paired phone while both
            devices are on the same network. This uses your existing cc-sync
            pairing.
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-4">
          <div className="flex items-center justify-between gap-3 rounded-lg border bg-card p-4">
            <div className="space-y-1">
              <Badge variant={status?.running ? 'default' : 'secondary'}>
                {status?.running ? 'Available' : 'Off'}
              </Badge>
              <p className="text-xs text-muted-foreground">
                {status?.running
                  ? 'Paired devices can browse and read while this computer stays on.'
                  : 'Start streaming to make local books available.'}
              </p>
            </div>
            <Button
              onClick={toggle}
              disabled={busy}
              variant={status?.running ? 'outline' : 'default'}
              className="shrink-0 gap-2"
            >
              {status?.running ? 'Stop' : 'Start'}
            </Button>
          </div>
          {error && <p className="text-sm text-destructive">{error}</p>}
          {status?.running && (
            <div className="space-y-2">
              <p className="flex items-center gap-2 text-sm font-medium">
                Connection addresses
              </p>
              <p className="text-xs text-muted-foreground">
                On your phone, pair with this computer in Device Sync. Then open
                Home and select the desktop under Library source. If discovery
                fails, enter one of these addresses in Device Sync.
              </p>
              {status.lan_addresses.map((address) => (
                <div
                  key={address}
                  className="flex items-center justify-between gap-2 rounded-md border px-3 py-2"
                >
                  <span className="truncate font-mono text-xs">{address}</span>
                  <Button
                    variant="ghost"
                    size="sm"
                    title="Copy address"
                    onClick={() => void navigator.clipboard.writeText(address)}
                  >
                    Copy
                  </Button>
                </div>
              ))}
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
