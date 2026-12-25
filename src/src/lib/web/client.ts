import init, { WebClient } from 'cosmic-web';

/**
 * The Rust client, compiled to WebAssembly (`src-tauri/crates/cosmic-web`).
 * Alias `cosmic-web` leads to what `scripts/build-wasm.mjs` produces.
 */

let instance: WebClient | null = null;

export async function loadClient(): Promise<WebClient> {
  if (!instance) {
    await init();
    instance = new WebClient(window.location.origin);
  }
  return instance;
}

export function client(): WebClient {
  if (!instance) throw new Error('The browser client is not loaded yet');
  return instance;
}
