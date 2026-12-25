import { useEffect, useState } from 'react';
import { invoke, convertFileSrc } from '@tauri-apps/api/core';

const requests = new Map<string, Promise<string>>();
const pending: Array<{
  key: string;
  bookPath: string;
  pageIndex: number;
  scale: number;
  resolve: (value: string) => void;
  reject: (reason: unknown) => void;
}> = [];
let working = false;

function scaleFactor() {
  return localStorage.getItem('cosmic_upscale_factor') === '4x' ? 4 : 2;
}

async function drain() {
  if (working) return;
  working = true;
  while (pending.length) {
    const job = pending.shift()!;
    try {
      const path = await invoke<string>('upscale_page', {
        bookPath: job.bookPath,
        pageIndex: job.pageIndex,
        scale: job.scale,
      });
      job.resolve(convertFileSrc(path));
    } catch (error) {
      requests.delete(job.key);
      job.reject(error);
    }
  }
  working = false;
}

function requestPage(
  bookPath: string,
  pageIndex: number,
  urgent = false
): Promise<string> {
  const scale = scaleFactor();
  const key = `${bookPath}\0${pageIndex}\0${scale}`;
  const existing = requests.get(key);
  if (existing) {
    if (urgent) {
      const queued = pending.findIndex((job) => job.key === key);
      if (queued > 0) pending.unshift(...pending.splice(queued, 1));
    }
    return existing;
  }
  const promise = new Promise<string>((resolve, reject) => {
    const job = { key, bookPath, pageIndex, scale, resolve, reject };
    if (urgent) pending.unshift(job);
    else pending.push(job);
  });
  requests.set(key, promise);
  void drain();
  return promise;
}

export async function precacheUpscaledPages(
  bookPath: string,
  count: number,
  enabled: boolean
) {
  if (!enabled || !bookPath) return;
  const installed = await invoke<boolean>('check_upscaler_model').catch(
    () => false
  );
  if (!installed) return;
  for (let page = 0; page < count; page++) {
    void requestPage(bookPath, page).catch(() => undefined);
  }
}

export function useUpscaledPage(
  originalSrc: string | null,
  bookPath: string,
  pageIndex: number,
  enabled: boolean
) {
  const key = `${bookPath}\0${pageIndex}\0${scaleFactor()}`;
  const [result, setResult] = useState<{ key: string; src: string } | null>(
    null
  );
  const [settledKey, setSettledKey] = useState<string | null>(null);
  const active = enabled && !!originalSrc && !!bookPath && pageIndex >= 0;

  useEffect(() => {
    if (!active) return;
    let cancelled = false;
    requestPage(bookPath, pageIndex, true)
      .then((src) => {
        if (!cancelled) {
          setResult({ key, src });
          setSettledKey(key);
        }
      })
      .catch((error) => {
        if (!cancelled) {
          console.warn('Upscaling failed:', error);
          setSettledKey(key);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [active, bookPath, pageIndex, key]);

  const ready = active && result?.key === key;
  return {
    src: ready ? result.src : originalSrc,
    isUpscaling: active && !ready && settledKey !== key,
    isUpscaled: ready,
  };
}
