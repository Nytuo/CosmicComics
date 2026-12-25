/** Kept by hand: the module only exists once the WebAssembly part is built. */
declare module 'cosmic-web' {
  export default function init(): Promise<unknown>;

  export class WebClient {
    constructor(base: string);
    supports(command: string): boolean;
    call(command: string, args: unknown): Promise<unknown>;
    mediaUrl(path: string): string | undefined;
    info(): Promise<unknown>;
    me(): Promise<unknown>;
    login(username: string, password: string): Promise<unknown>;
    setup(code: string, username: string, password: string): Promise<unknown>;
    oidcAddress(): Promise<string>;
    logout(): Promise<void>;
  }
}
