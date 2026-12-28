// The built app under the desktop and phone apps' Content-Security-Policy (project app-csp in
// playwright.config.ts; fixtures/serve-webui.mjs APP_CSP=1). The other tests run without one, so
// code the apps refuse would pass them and fail only in the apps.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const CSP = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8")).app.security.csp as string;

test("the app starts under the apps' policy and nothing it does is refused", async ({ page }) => {
  const { errors } = watchErrors(page);
  const refused: string[] = [];
  await page.exposeFunction("__cspRefused", (what: string) => void refused.push(what));
  await page.addInitScript(() => {
    document.addEventListener("securitypolicyviolation", (e) => {
      (window as unknown as { __cspRefused: (w: string) => void }).__cspRefused(`${e.violatedDirective} ${e.blockedURI}`);
    });
  });
  await seedConsole(page);
  await mockEngine(page);
  const answer = await page.goto("/#/home");
  // The policy is the one the apps send, not a test's own.
  expect(answer?.headers()["content-security-policy"]).toBe(CSP);
  await openScreen(page, "/home", "Home");
  await openScreen(page, "/faq", "Help");
  await openScreen(page, "/connection?tab=health", "Health Check");
  await openScreen(page, "/volumes", "Volumes");
  expect(refused).toEqual([]);
  expect(errors).toEqual([]);
  // Room voice is decoded by WebAssembly, and a picked user picture shows from a blob: address.
  const can = await page.evaluate(async () => {
    const wasm = await WebAssembly.instantiate(new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0])).then(
      () => true,
      () => false,
    );
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"></svg>`;
    const picture = await new Promise<boolean>((resolve) => {
      const img = new Image();
      img.onload = () => resolve(true);
      img.onerror = () => resolve(false);
      img.src = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
    });
    return { wasm, picture };
  });
  expect(can).toEqual({ wasm: true, picture: true });
  expect(refused).toEqual([]);
  // A video clip plays from the engine, and so does a picture.
  for (const what of ["media-src", "img-src"]) expect(CSP).toMatch(new RegExp(`${what}[^;]* http://127\\.0\\.0\\.1:19310`));
  // The phone and desktop apps' engine is at another address than their page. Answered here.
  const clip = readFileSync(fileURLToPath(new URL("./fixtures/clip.webm", import.meta.url)));
  await page.route("http://127.0.0.1:29555/**", (route) => route.fulfill({ contentType: "video/webm", body: clip }));
  const width = await page.evaluate(
    () =>
      new Promise<number>((resolve) => {
        const v = document.createElement("video");
        v.onloadedmetadata = () => resolve(v.videoWidth);
        v.onerror = () => resolve(-1);
        v.src = "http://127.0.0.1:29555/api/ps4/captures/file?path=clip.mp4";
      }),
  );
  expect(width).toBe(64);
  expect(refused).toEqual([]);
  // Nothing wider: text is never run as code.
  expect(CSP).not.toContain("'unsafe-eval'");
  // And the policy really applies: an inline script is refused.
  await page.evaluate(() => {
    const s = document.createElement("script");
    s.textContent = "window.__inlineRan = true";
    document.head.appendChild(s);
  });
  expect(await page.evaluate(() => (window as unknown as { __inlineRan?: boolean }).__inlineRan ?? false)).toBe(false);
  await expect.poll(() => refused.length).toBeGreaterThan(0);
  expect(refused.every((r) => r.startsWith("script-src"))).toBe(true);
});
