import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import path from 'path';

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

const src = (file: string) => path.resolve(__dirname, 'src', file);

/**
 * `--mode web` builds the browser client of a Cosmic Comics server: the same
 * screens, with what only the app has replaced by a browser version.
 */
const WEB_ALIASES = [
  { find: '@/lib/platform', replacement: src('lib/web/platform.tsx') },
  { find: '@tauri-apps/api/core', replacement: src('lib/web/tauri/core.ts') },
  { find: '@tauri-apps/api/event', replacement: src('lib/web/tauri/event.ts') },
  {
    find: '@tauri-apps/api/window',
    replacement: src('lib/web/tauri/window.ts'),
  },
  {
    find: '@tauri-apps/plugin-dialog',
    replacement: src('lib/web/tauri/dialog.ts'),
  },
  {
    find: '@tauri-apps/plugin-opener',
    replacement: src('lib/web/tauri/opener.ts'),
  },
  { find: '@aptabase/tauri', replacement: src('lib/web/tauri/aptabase.ts') },
  {
    find: 'cosmic-web',
    replacement: path.resolve(
      __dirname,
      'src-tauri/target/cosmic-web/cosmic_web.js'
    ),
  },
];

// https://vite.dev/config/
export default defineConfig(async ({ mode }) => ({
  plugins: [react(), tailwindcss()],

  resolve: {
    alias: [
      ...(mode === 'web' ? WEB_ALIASES : []),
      { find: '@', replacement: src('') },
    ],
  },

  build: { outDir: mode === 'web' ? 'dist-web' : 'dist' },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    // `npm run dev:web` talks to a server started next to it.
    proxy:
      mode === 'web'
        ? {
            // @ts-expect-error process is a nodejs global
            '/api': process.env.COSMIC_SERVER ?? 'http://localhost:5577',
          }
        : undefined,
    host: host || false,
    hmr: host
      ? {
          protocol: 'ws',
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ['**/src-tauri/**'],
    },
  },
}));
