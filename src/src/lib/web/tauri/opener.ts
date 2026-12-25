/** Replaces `@tauri-apps/plugin-opener`. */
export async function openUrl(url: string | URL) {
  window.open(url, '_blank', 'noopener,noreferrer');
}

export async function openPath() {
  throw new Error('Files stay on the server');
}
