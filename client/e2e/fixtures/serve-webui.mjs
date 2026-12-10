#!/usr/bin/env node
// The built web UI (client/dist, from `npm run build:vite`) served the way the engine serves it
// (engine webui.rs `page_shell`): index.html gets `<meta name="ps4upload-base" content="">`, so
// the app calls /api/ on this same address. Nothing here answers /api/: each test intercepts
// those calls in the browser (e2e/fixtures/engine.ts), and one that slips through gets a 503.
//
//   PORT=14480 node e2e/fixtures/serve-webui.mjs
//
// APP_CSP=1 sends every answer with the apps' Content-Security-Policy (src-tauri/tauri.conf.json
// app.security.csp), for the e2e project "app-csp": code the desktop and phone apps refuse (an
// inline script, a blob: worker, a call to another address) fails there instead of only in the
// apps, which no other test runs.

import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const DIST = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../dist");
/** The website's built pages (npm run build:join / build:pad / build:rooms write them there). */
const SITE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../site");
const PORT = Number(process.env.PORT) || 14480;
const CSP =
  process.env.APP_CSP === "1"
    ? JSON.parse(await readFile(path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../src-tauri/tauri.conf.json"), "utf8"))
        .app.security.csp
    : null;
/** The headers every answer carries (the CSP in the app-csp project). */
const base = CSP ? { "Content-Security-Policy": CSP } : {};

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".woff2": "font/woff2",
  ".webmanifest": "application/manifest+json",
};

async function page() {
  const html = await readFile(path.join(DIST, "index.html"), "utf8");
  return html
    .replace("<head>", '<head><meta name="ps4upload-base" content="">')
    .replaceAll('"./', '"/');
}

createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", "http://localhost");
  if (url.pathname.startsWith("/api/")) {
    res.writeHead(503, { ...base, "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: "not mocked in this test", reason: "internal" }));
    return;
  }
  // The website's pages (site/: /site/join/, /site/pad/, /site/rooms/), as GitHub Pages serves
  // them: a folder answers with its index.html.
  if (url.pathname.startsWith("/site/")) {
    const rel = path.normalize(decodeURIComponent(url.pathname.slice("/site/".length))).replace(/^(\.\.[/\\])+/, "");
    let file = path.join(SITE, rel);
    if (!file.startsWith(SITE)) file = SITE;
    if (url.pathname.endsWith("/")) file = path.join(file, "index.html");
    try {
      const body = await readFile(file);
      res.writeHead(200, { "Content-Type": TYPES[path.extname(file)] ?? "application/octet-stream" });
      res.end(body);
    } catch {
      res.writeHead(404);
      res.end();
    }
    return;
  }
  const rel = path.normalize(decodeURIComponent(url.pathname)).replace(/^(\.\.[/\\])+/, "");
  const file = path.join(DIST, rel);
  try {
    if (url.pathname === "/" || url.pathname === "/index.html" || !file.startsWith(DIST)) {
      res.writeHead(200, { ...base, "Content-Type": TYPES[".html"] });
      res.end(await page());
      return;
    }
    const body = await readFile(file);
    res.writeHead(200, { ...base, "Content-Type": TYPES[path.extname(file)] ?? "application/octet-stream" });
    res.end(body);
  } catch {
    res.writeHead(404, base);
    res.end();
  }
}).listen(PORT, "127.0.0.1", () => {
  process.stdout.write(`web UI from ${DIST} on http://127.0.0.1:${PORT}${CSP ? " (apps' CSP)" : ""}\n`);
});
