import { defineConfig, devices } from "@playwright/test";

// The browser smoke test (e2e/): the built web UI (`npm run build:vite` first) served the way the
// engine serves it, with every /api/ call answered in the browser by a made-up engine. Its own
// port, so a dev server on 1430 is neither in the way nor tested by accident; PS4UPLOAD_E2E_PORT
// moves it when two checkouts run the suite at once.
const port = Number(process.env.PS4UPLOAD_E2E_PORT) || 14480;
// The same build served with the desktop and phone apps' Content-Security-Policy (project app-csp).
const cspPort = port + 1;

export default defineConfig({
  testDir: "./e2e",
  outputDir: "../output/playwright/test-results",
  fullyParallel: true,
  // A committed test.only would run one test and report green.
  forbidOnly: !!process.env.CI,
  timeout: 60_000,
  // One retry tells a flake from a failure, and a flake fails the run too.
  retries: process.env.CI ? 1 : 0,
  failOnFlakyTests: !!process.env.CI,
  reporter: process.env.CI
    ? [["line"], ["html", { outputFolder: "../output/playwright/report", open: "never" }]]
    : "line",
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    locale: "en-US",
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [
    { name: "chromium-desktop", testIgnore: /app-csp\.spec\.ts/, use: { ...devices["Desktop Chrome"] } },
    // The build under the apps' Content-Security-Policy (fixtures/serve-webui.mjs APP_CSP=1): what
    // only breaks in the packaged apps. Its own check, and a walk through every screen.
    {
      name: "app-csp",
      testMatch: /(app-csp|smoke)\.spec\.ts/,
      grep: /under the apps' policy|every screen renders with a PS4 whose helper answers/,
      use: { ...devices["Desktop Chrome"], baseURL: `http://127.0.0.1:${cspPort}` },
    },
  ],
  webServer: [
    {
      command: "node e2e/fixtures/serve-webui.mjs",
      env: { PORT: String(port) },
      url: `http://127.0.0.1:${port}`,
      reuseExistingServer: false,
      timeout: 30_000,
    },
    {
      command: "node e2e/fixtures/serve-webui.mjs",
      env: { PORT: String(cspPort), APP_CSP: "1" },
      url: `http://127.0.0.1:${cspPort}`,
      reuseExistingServer: false,
      timeout: 30_000,
    },
  ],
});
