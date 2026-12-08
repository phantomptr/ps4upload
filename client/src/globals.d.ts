/// <reference types="vite/client" />

/** The repo's VERSION, set by vite.config.ts. */
declare const __APP_VERSION__: string;

/** The repo's CHANGELOG.md as text, read at build time (vite.config.ts). */
declare module "virtual:changelog" {
  const text: string;
  export default text;
}
