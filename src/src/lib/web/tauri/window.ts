/** Replaces the part of `@tauri-apps/api/window` the reader uses. */
export class Window {
  static getCurrent = () => new Window();

  async isFullscreen() {
    return document.fullscreenElement !== null;
  }

  async setFullscreen(on: boolean) {
    if (on) await document.documentElement.requestFullscreen();
    else if (document.fullscreenElement) await document.exitFullscreen();
  }
}

export const getCurrentWindow = Window.getCurrent;
