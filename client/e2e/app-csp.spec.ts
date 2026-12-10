// The built app under the desktop and phone apps' Content-Security-Policy (project app-csp in
// playwright.config.ts; fixtures/serve-webui.mjs APP_CSP=1). The other tests run without one, so
// code the apps refuse would pass them and fail only in the apps.
import { readFileSync } from "node:fs";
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
