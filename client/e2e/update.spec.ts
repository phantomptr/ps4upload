// The app's own update, against a made-up app shell (no real app, engine or download).
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole } from "./fixtures/engine";

const check = {
  available: true,
  current_version: "0.0.8",
  latest_version: "99.9.9",
  notes: "- **Faster uploads.** They are faster.",
  pub_date: "2026-12-10T00:00:00Z",
  download_url: "https://github.com/phantomptr/ps4upload/releases/download/v99.9.9/PS4Upload-99.9.9-mac-arm64.dmg",
  download_filename: "PS4Upload-99.9.9-mac-arm64.dmg",
  sha256: "a".repeat(64),
};

/** The app's native side, answering only what the update asks. */
async function fakeApp(page: Page, answers: Record<string, unknown>) {
  await page.addInitScript((over) => {
    const w = window as unknown as Record<string, unknown>;
    const asked: string[] = [];
    w.__asked = asked;
    w.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
      transformCallback: () => 1,
      convertFileSrc: (p: string) => p,
      invoke: (cmd: string, args?: { source?: string }) => {
        asked.push(cmd);
        if (cmd.startsWith("update_") && args?.source) asked.push(`${cmd} from ${args.source}`);
        if (!(cmd in over)) return Promise.resolve(null);
        const v = over[cmd] as { __reject?: string };
        return v && v.__reject ? Promise.reject(new Error(v.__reject)) : Promise.resolve(v);
      },
    };
    w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
  }, answers);
}
const asked = (page: Page) => page.evaluate(() => (window as unknown as { __asked: string[] }).__asked);

const idleEngine = (path: string) => {
  if (path === "/api/transfers") return { body: { transfers: [] } };
  if (path === "/api/stream/status") return { body: { live: null, destinations: [], presets: [] } };
  if (path === "/api/ps4/rp/status") return { body: { registered: false, session: "idle" } };
  return undefined;
};

test("a new release downloads by itself, installs on quit, and can restart now", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, idleEngine);
  await fakeApp(page, {
    update_check: check,
    update_can_self_install: true,
    update_download: { path: "/tmp/u/PS4Upload-99.9.9-mac-arm64.dmg", bytes: 1, can_install: true, needs_password: false, verified: true },
    update_install_on_quit: true,
    update_old_downloads: { count: 0, bytes: 0 },
  });
  await openScreen(page, "/settings", "Settings");
  const row = page.getByTestId("settings-update-row");
  await expect(row).toContainText("v99.9.9 ready", { timeout: 15_000 });
  await expect(row).toContainText("installs when you quit");
  await row.getByRole("button", { name: "Details" }).click();
  await expect(page.getByRole("dialog")).toContainText("Faster uploads.");
  await page.keyboard.press("Escape");
  expect(await asked(page)).not.toContain("update_install");
  await row.getByRole("button", { name: "Restart now" }).click();
  await expect.poll(() => asked(page)).toContain("update_install");
});

test("a copy that can't install by itself offers Download, and a failure says why", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, idleEngine);
  await fakeApp(page, {
    update_check: check,
    update_can_self_install: false,
    update_download: { __reject: '{"code":"update_checksum"}' },
    update_old_downloads: { count: 0, bytes: 0 },
  });
  await openScreen(page, "/settings", "Settings");
  const row = page.getByTestId("settings-update-row");
  await row.getByRole("button", { name: "Download" }).click();
  await expect(row).toContainText("Update download failed");
  await expect(page.getByText("doesn't match this release's checksum", { exact: false })).toBeVisible();
  await row.getByRole("button", { name: "Skip this version" }).click();
  await expect(row).toHaveCount(0);
});

test("Update from: the choice stays, goes with the next check, and Settings says where it came from", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, idleEngine);
  await fakeApp(page, {
    update_check: { ...check, source: "github" },
    update_mirrors: ["sourceforge"],
    update_can_self_install: false,
    update_old_downloads: { count: 0, bytes: 0 },
  });
  await openScreen(page, "/changelog", "Help");
  const from = page.getByLabel("Update from");
  await expect(from).toHaveValue("auto");
  await expect(page.getByTestId("update-source")).toHaveText("From GitHub", { timeout: 15_000 });
  await from.selectOption({ label: "SourceForge" });
  await page.getByRole("button", { name: "Check for updates" }).last().click();
  await expect.poll(() => asked(page)).toContain("update_check from sourceforge");
  await expect(page.getByTestId("update-source")).toContainText("From GitHub: SourceForge doesn't have this version");
  await page.reload();
  await expect(from).toHaveValue("sourceforge");
});

test("the search finds Update from by the places' names, in the palette and in Settings", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, idleEngine);
  await fakeApp(page, { update_check: check, update_mirrors: ["sourceforge"], update_can_self_install: false });
  await openScreen(page, "/home", "Home");
  for (const word of ["sourceforge", "github", "镜像"]) {
    await page.keyboard.press("Control+k");
    await page.getByRole("dialog").getByRole("combobox").fill(word);
    await page.getByRole("option", { name: "Update from" }).click();
    await expect(page).toHaveURL(/#\/settings#updates$/);
  }
  await expect(page.getByLabel("Update from")).toBeVisible();
  await page.getByLabel("Search settings").fill("sourceforge");
  await expect(page.getByLabel("Update from")).toBeVisible();
});

test("a failed install says so on every screen, with Try again", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, idleEngine);
  await fakeApp(page, {
    update_check: check,
    update_can_self_install: true,
    update_last_install: { version: "99.9.9", installed: false, message: "the zip could not be opened", new: true },
    update_old_downloads: { count: 0, bytes: 0 },
  });
  await openScreen(page, "/home", "Home");
  const banner = page.getByTestId("update-banner");
  await expect(banner).toContainText("Update didn't install — v99.9.9", { timeout: 15_000 });
  await expect(banner.getByRole("button", { name: "Try again" })).toBeVisible();
  expect(await asked(page)).not.toContain("update_download");
});

test("a PS4 running a newer helper says to update this app", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/status" ? { body: { ok: true, firmware: "9.00", version: "99.9.9", paired: true } } : idleEngine(path),
  );
  await openScreen(page, "/files", "Files");
  await expect(page.getByTestId("update-banner")).toContainText("99.9.9");
});
