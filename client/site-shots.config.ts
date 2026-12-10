// The website's screenshots (site-shots/site-shots.spec.ts): not part of the test suite. It serves
// the built web UI (npm run build:vite first) the way the browser tests do; PS4UPLOAD_E2E_PORT
// moves its port.
import { defineConfig, devices } from "@playwright/test";

const port = Number(process.env.PS4UPLOAD_E2E_PORT) || 14480;

export default defineConfig({
  testDir: "./site-shots",
  outputDir: "../output/playwright/site-shots",
  timeout: 120_000,
  fullyParallel: true,
  retries: 2,
  workers: 2,
  reporter: "line",
  // The same dates on every computer, and never a sound.
  use: {
    ...devices["Desktop Chrome"],
    baseURL: `http://127.0.0.1:${port}`,
    viewport: { width: 1600, height: 1000 },
    timezoneId: "UTC",
    reducedMotion: "reduce",
    launchOptions: { args: ["--mute-audio"] },
  },
  webServer: {
    command: "node e2e/fixtures/serve-webui.mjs",
    env: { PORT: String(port) },
    url: `http://127.0.0.1:${port}`,
    reuseExistingServer: false,
    timeout: 30_000,
  },
});
