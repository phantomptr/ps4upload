// Files' Download from a link and Rename from title, Health's one-click fixes and leftover files,
// Clean up's "Space no file uses", and Games' install links, in a real browser against the made-up
// engine (fixtures/engine.ts). No engine runs and no PS4 is contacted.
import { expect, test, type Request } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

const GIB = 1024 ** 3;
const file = (name: string, size = 2048) => ({ name, kind: "file", size, mtime: 1765000000 });

function listing(req: Request): Answer {
  const path = new URL(req.url()).searchParams.get("path") ?? "/";
  return { body: { path, entries: path === "/data/pkg" ? [file("x.pkg", 4096)] : [], more: false } };
}

test("a link's file is queued into the open folder, under the link's file name", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/transfers" && req.method() === "POST") {
      sent = bodyOf(req);
      return { body: { id: "t1" } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata%2Fpkg");
  await page.getByRole("toolbar", { name: "File actions" }).getByRole("button", { name: "Other ways to add" }).click();
  await page.getByRole("menuitem", { name: "Download from a link" }).click();
  const dialog = page.getByRole("dialog", { name: "Download from a link" });
  await dialog.getByRole("textbox", { name: "Link" }).fill("https://example.com/files/");
  await dialog.getByRole("button", { name: "Download" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("This link doesn't end in a file name. Use a direct link to the file.");
  expect(sent).toBeNull();
  await dialog.getByRole("textbox", { name: "Link" }).fill("https://example.com/files/My%20Game.pkg?x=1");
  await expect(dialog.getByText("Saved on the PS4 as My Game.pkg")).toBeVisible();
  await dialog.getByRole("button", { name: "Download" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("Downloading My Game.pkg to the PS4.")).toBeVisible();
  expect(sent).toMatchObject({ addr: "192.0.2.10", src: "https://example.com/files/My%20Game.pkg?x=1", dest: "/data/pkg" });
  expect(errors).toEqual([]);
});

test("a package on the PS4 is renamed from its title", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let asked: Record<string, unknown> | null = null;
  let renamed: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/ps4/packages/names") {
      asked = bodyOf(req);
      return {
        body: {
          title: "Resident Evil 2",
          title_id: "CUSA33878",
          content_id: "UP0102-CUSA33878_00-RE2RBIOHAZARD200",
          version: "01.00",
          kind: "game",
          names: [
            { pattern: "{title} [{title_id}] [v{version}] [{kind}]", name: "Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg" },
            { pattern: "{title} ({title_id}) v{version}", name: "Resident Evil 2 (CUSA33878) v01.00.pkg" },
          ],
        },
      };
    }
    if (path === "/api/ps4/fs/rename") {
      renamed = bodyOf(req);
      return { body: { ok: true } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata%2Fpkg");
  await page.getByRole("button", { name: "More for x.pkg" }).click();
  await page.getByRole("menuitem", { name: "Rename from title" }).click();
  const dialog = page.getByRole("dialog", { name: "Rename from title" });
  await dialog.getByRole("button", { name: "Resident Evil 2 (CUSA33878) v01.00.pkg" }).click();
  await expect(dialog.getByRole("textbox", { name: "Name" })).toHaveValue("Resident Evil 2 (CUSA33878) v01.00.pkg");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog).toHaveCount(0);
  expect(asked).toMatchObject({ addr: "192.0.2.10", path: "/data/pkg/x.pkg" });
  expect(renamed).toMatchObject({ from: "/data/pkg/x.pkg", to: "/data/pkg/Resident Evil 2 (CUSA33878) v01.00.pkg" });
  expect(errors).toEqual([]);
});

test("Health sets the clock in one click, and deletes leftover files only after listing them", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let fixed: Record<string, unknown> | null = null;
  const asked = await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/time/sync") return { body: { ok: true } };
    if (path === "/api/ps4/health/junk")
      return {
        body: {
          findings: [
            { id: "leftover:/data/pkg/a.pkg.ava-part", kind: "leftover", path: "/data/pkg/a.pkg.ava-part", size: 2 * GIB, fix: "delete" },
            { id: "leftover:/data/ps4upload/speedtest/ps4upload-speedtest.bin", kind: "leftover", path: "/data/ps4upload/speedtest/ps4upload-speedtest.bin", size: 1024, fix: "delete" },
          ],
          total_bytes: 2 * GIB + 1024,
        },
      };
    if (path === "/api/ps4/health/fix") {
      fixed = bodyOf(req);
      const ids = (fixed.ids as string[]) ?? [];
      return { body: { results: ids.map((id) => ({ id, ok: true, fix: "delete", job: "j" })) } };
    }
    return undefined;
  });
  await openScreen(page, "/connection?tab=health", "Health Check");
  // The clock is 10 minutes ahead (the made-up engine's answer).
  await page.getByTestId("health-fix-clock").click();
  await expect(page.getByText("Done.")).toBeVisible();
  expect(asked).toContain("/api/ps4/time/sync");

  const junk = page.getByTestId("health-check-junk");
  await expect(junk.getByText("Leftover files: 2, taking", { exact: false })).toBeVisible();
  await junk.getByRole("button", { name: "Fix" }).click();
  const dialog = page.getByRole("dialog", { name: "Delete leftover files?" });
  await expect(dialog.getByText("/data/pkg/a.pkg.ava-part")).toBeVisible();
  await expect(dialog.getByText("/data/ps4upload/speedtest/ps4upload-speedtest.bin")).toBeVisible();
  expect(fixed).toBeNull();
  await dialog.getByRole("button", { name: "Delete them" }).click();
  await expect(page.getByText("Deleted: 2.")).toBeVisible();
  expect(fixed).toMatchObject({
    addr: "192.0.2.10",
    ids: ["leftover:/data/pkg/a.pkg.ava-part", "leftover:/data/ps4upload/speedtest/ps4upload-speedtest.bin"],
  });
  expect(errors).toEqual([]);
});

test("Health keeps what the last check found for when the PS4 does not answer", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let up = true;
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/status" && !up) return { body: { ok: false } };
    if (path === "/api/ps4/health/junk") return { body: { findings: [], total_bytes: 0 } };
    return undefined;
  });
  await openScreen(page, "/connection?tab=health", "Health Check");
  await expect(page.getByTestId("health-fix-clock")).toBeVisible();
  await expect.poll(() => page.evaluate(() => window.localStorage.getItem("ps4upload.health.last.v1"))).toContain("health_clock_ahead");
  const last = page.locator("section", { has: page.getByRole("heading", { name: /^Last check: / }) });
  await expect(last).toHaveCount(0);

  up = false;
  await page.reload();
  await expect(last.getByTestId("health-check-clock")).toBeVisible();
  // Nothing in it acts on a PS4 that is not there.
  await expect(last.getByRole("button")).toHaveCount(0);
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/health.png` });
  expect(errors).toEqual([]);
});

test("Clean up finds space no file uses on a USB drive", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const walked: string[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/volumes")
      return {
        body: {
          ok: true,
          volumes: [
            { path: "/user", fs: "ufs", total: 862e9, free: 412e9, writable: true },
            { path: "/mnt/usb0", fs: "exfatfs", total: 100 * GIB, free: 80 * GIB, writable: true },
          ],
        },
      };
    if (path === "/api/ps4/disk-usage") {
      walked.push(String(bodyOf(req).path));
      return {
        body: { id: "w1", kind: "disk_usage", path: "/mnt/usb0", state: "done", dirs_scanned: 3, files: 4, bytes: 12 * GIB, skipped: 0, elapsed_ms: 50 },
      };
    }
    return undefined;
  });
  await openScreen(page, "/cleanup", "Clean Up");
  const card = page.getByTestId("cleanup-held");
  await card.getByRole("button", { name: "Check USB drive 1" }).click();
  await expect(card.getByText("On USB drive 1, 8.00 GiB is used but no file holds it.", { exact: false })).toBeVisible();
  await expect(card.getByText("restarting the PS4 lets go of everything", { exact: false })).toBeVisible();
  expect(walked).toEqual(["/mnt/usb0"]);
  expect(errors).toEqual([]);
});

test("Games lists the install links this computer serves, and Stop ends one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let links = [
    { id: "aa", name: "UP0000-CUSA07211_00-GAMEONE000000000", url: "http://192.0.2.5:19311/pkg-host/aa/x.pkg", size: 4 * GIB, sent: GIB, requests: 3, idle_s: 1, src: "/games/x.pkg" },
  ];
  let stopped: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/install/links") return { body: { links } };
    if (path === "/api/ps4/install/links/stop") {
      stopped = bodyOf(req);
      links = [];
      return { body: { stopped: 1 } };
    }
    return undefined;
  });
  await openScreen(page, "/games", "Games");
  await page.getByRole("button", { name: "Serving 1" }).click();
  const dialog = page.getByRole("dialog", { name: "Install links" });
  await expect(dialog.getByText("UP0000-CUSA07211_00-GAMEONE000000000")).toBeVisible();
  await expect(dialog.getByText("http://192.0.2.5:19311/pkg-host/aa/x.pkg")).toBeVisible();
  await expect(dialog.getByText(/ of .* sent$/)).toBeVisible();
  await dialog.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(dialog.getByText("Nothing is being served now.")).toBeVisible();
  expect(stopped).toEqual({ ids: ["aa"] });
  expect(errors).toEqual([]);
});
