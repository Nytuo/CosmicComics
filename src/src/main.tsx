import React, { Suspense } from 'react';
import ReactDOM from 'react-dom/client';
import App from './App.tsx';
import './i18n.ts';
import { Gate, prepare } from '@/lib/platform';
import { followMovedFolder } from '@/lib/movedFolder.ts';
import { SuspensePage } from './pages/SuspensePage.tsx';

const savedTheme = localStorage.getItem('theme') || 'dark';
document.documentElement.classList.add(`theme-${savedTheme}`);

async function start() {
  if (import.meta.env.DEV) {
    // `?mock=mobile|desktop` runs the UI against fake data (see dev/mockTauri.ts).
    const asked = new URLSearchParams(window.location.search).get('mock');
    if (asked === 'off') sessionStorage.removeItem('mockTauri');
    else if (asked) sessionStorage.setItem('mockTauri', asked);
    if (
      sessionStorage.getItem('mockTauri') &&
      !('__TAURI_INTERNALS__' in window)
    ) {
      (await import('./dev/mockTauri.ts')).installTauriMock();
    }
  }

  await prepare();
  await followMovedFolder();

  ReactDOM.createRoot(document.getElementById('root')!).render(
    <React.StrictMode>
      <Suspense fallback={<SuspensePage />}>
        <Gate>
          <App />
        </Gate>
      </Suspense>
    </React.StrictMode>
  );
}

start();
