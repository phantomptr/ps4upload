import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { oneLangPerSelector } from "./vite.pagePlugins.ts";

/**
 * The What's new screen shows the repo-root CHANGELOG.md, read at build time. A virtual module rather
 * than `../../CHANGELOG.md?raw`: the dev server serves a file outside the client folder as raw
 * text, not as a module, so the screen would break there.
 */
function bundledChangelog(): Plugin {
  const file = fileURLToPath(new URL("../CHANGELOG.md", import.meta.url));
  return {
    name: "ps4upload-changelog",
    resolveId(id) {
      return id === "virtual:changelog" ? "\0virtual:changelog" : undefined;
    },
    load(id) {
      if (id !== "\0virtual:changelog") return undefined;
      this.addWatchFile(file);
      return `export default ${JSON.stringify(readFileSync(file, "utf8"))};`;
    },
  };
}

// The app's version is the repo's VERSION file (one number for the payload, engine and app).
const APP_VERSION = readFileSync(
  fileURLToPath(new URL("../VERSION", import.meta.url)),
  "utf8",
).trim();

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;
// The React runtime packages that go in their own long-lived vendor chunk.
const REACT_PACKAGES =
  /[\\/]node_modules[\\/](react|react-dom|react-router|scheduler)[\\/]/;
// Dev server port (live reload uses the next one up). 1430, so it can run next to
// PS5Upload's dev server (1420).
// @ts-expect-error process is a nodejs global
const port = Number(process.env.PS4UPLOAD_VITE_PORT) || 1430;

export default defineConfig({
  plugins: [react(), tailwindcss(), bundledChangelog(), oneLangPerSelector()],
  define: {
    __APP_VERSION__: JSON.stringify(APP_VERSION),
  },
  clearScreen: false,
  base: "./",
  server: {
    port,
    strictPort: true,
    // An explicit IPv4 address, not "localhost": Vite binds the first address localhost
    // resolves to, which on macOS is ::1 alone, and the desktop WebView then cannot load devUrl.
    host: host || "127.0.0.1",
    hmr: host ? { protocol: "ws", host, port: port + 1 } : undefined,
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    // A conservative target: the Android System WebView can be an old Chromium, and modern
    // syntax (`??=`, `?.`) left un-lowered crashes it after the first screen.
    target:
      process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome105" : "safari13",
    chunkSizeWarningLimit: 900,
    // Fonts stay files: a small one would be written into the stylesheet as a data: address, which
    // the desktop and phone apps' policy refuses.
    assetsInlineLimit: (file) => (file.endsWith(".woff2") ? false : undefined),
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (!id.includes("node_modules")) return;
          if (REACT_PACKAGES.test(id)) return "vendor-react";
          // mediabunny (instant replay's MP4 writer) has BigInt literals, which safari13 cannot
          // take: in the shared vendor chunk they would stop every screen loading on an old
          // WebView. Its own chunk is fetched only when a replay is saved, so there only that
          // fails.
          if (/[\\/]node_modules[\\/]mediabunny[\\/]/.test(id)) return "mediabunny";
          // The WebAssembly Opus decoder (lib/rpOpusWasm): fetched only on a device with no Opus
          // of its own, never in the shared vendor chunk every screen loads.
          if (/[\\/]node_modules[\\/](opus-decoder|@wasm-audio-decoders|simple-yenc|@eshaz[\\/]web-worker)[\\/]/.test(id)) {
            return "opus-decoder";
          }
          return "vendor";
        },
      },
    },
  },
  test: {
    // Fail any test that reaches the network (src/test-setup.ts).
    setupFiles: ["./src/test-setup.ts"],
    // e2e/ is the browser suite (playwright.config.ts), site-shots/ the website's pictures.
    exclude: ["**/node_modules/**", "**/.git/**", "src-tauri/**", "e2e/**", "site-shots/**"],
  },
});
