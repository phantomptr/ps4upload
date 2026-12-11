// Disk usage in a real browser, against the made-up engine (fixtures/engine.ts): a drive is
// measured, its folders listed largest first and opened one level at a time. No engine runs and
// no PS4 is contacted.
import { expect, test } from "@playwright/test";
import {
  FAILED_500,
  INTERNAL,
  INTERNAL_TEXT,
  bodyOf,
  mockEngine,
  openScreen,
  seedConsole,
  watchErrors,
  type Answer,
} from "./fixtures/engine";

const leaf = (name: string, bytes: number, extra: Record<string, unknown> = {}) => ({
  name,
  bytes,
  files: 1,
  dirs: 0,
  skipped: 0,
  children: [],
  top_files: [],
  ...extra,
});

/** /user with app (two games inside), home, and a system folder that was not read. */
const MEASURED: Answer = {
  body: {
    id: "du2",
    kind: "disk_usage",
    path: "/user",
    state: "done",
    dirs_scanned: 5,
    files: 3,
    bytes: 3_000_000,
    skipped: 1,
    elapsed_ms: 1500,
    tree: {
      name: "user",
      bytes: 3_000_000,
      files: 3,
      dirs: 3,
      skipped: 1,
      children: [
        {
          ...leaf("app", 2_500_000),
          dirs: 2,
          children: [leaf("CUSA07211", 2_000_000), leaf("CUSA00002", 500_000)],
          top_files: [{ name: "app.db", size: 1000 }],
        },
        leaf("home", 500_000),
        leaf("system", 0, { note: "system" }),
      ],
      top_files: [],
    },
  },
};

test("Disk usage asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/files?view=space", "Files");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("before a measure it says what to press, and the drives include each USB drive", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/volumes"
      ? {
          body: {
            ok: true,
            volumes: [
              { path: "/user", fs: "ufs", total: 862e9, free: 412e9, writable: true },
              { path: "/mnt/usb0", fs: "exfat", total: 64e9, free: 32e9, writable: true },
            ],
          },
        }
      : undefined,
  );
  await openScreen(page, "/files?view=space", "Files");
  await expect(page.getByText("Choose a drive and press Measure to see what takes its space.")).toBeVisible();
  const drive = page.getByRole("combobox", { name: /Drive or folder/ });
  await expect(drive.locator("option")).toHaveText([
    "Internal storage (/user)",
    "Data folder (/data)",
    "USB drive 1 (/mnt/usb0)",
  ]);
  expect(errors).toEqual([]);
});

test("Measure sizes the picked drive and lists its folders", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/disk-usage") {
      sent = bodyOf(req);
      return MEASURED;
    }
    return undefined;
  });
  await openScreen(page, "/files?view=space", "Files");
  await page.getByRole("combobox", { name: /Drive or folder/ }).selectOption("/data");
  await page.getByRole("button", { name: "Measure" }).click();
  await expect(page.getByText("Sizes in /user")).toBeVisible();
  expect(sent).toMatchObject({ addr: "192.0.2.10", path: "/data" });
  const folders = page.getByRole("region", { name: "Folders by size" });
  await expect(folders.getByRole("button", { name: "app", exact: true })).toBeVisible();
  await expect(folders.getByText("home", { exact: true })).toBeVisible();
  await expect(folders.getByText("A system folder: not read")).toBeVisible();
  await expect(page.getByText("1 folders were not read", { exact: false })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a folder opens one level down, and the path and Up lead back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/disk-usage" ? MEASURED : undefined));
  await openScreen(page, "/files?view=space", "Files");
  await page.getByRole("button", { name: "Measure" }).click();
  const folders = page.getByRole("region", { name: "Folders by size" });
  const up = folders.getByRole("button", { name: "Up one level" });
  await expect(up).toBeDisabled();
  await folders.getByRole("button", { name: "app", exact: true }).click();
  await expect(folders.getByText("CUSA07211", { exact: true })).toBeVisible();
  await expect(folders.getByText("app.db", { exact: true })).toBeVisible();
  const crumbs = folders.getByRole("navigation", { name: "Location" });
  await expect(crumbs.getByRole("button", { name: "app" })).toHaveAttribute("aria-current", "location");
  await up.click();
  await expect(folders.getByRole("button", { name: "app", exact: true })).toBeVisible();
  await folders.getByRole("button", { name: "app", exact: true }).click();
  await crumbs.getByRole("button", { name: "/user" }).click();
  await expect(folders.getByText("home", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a measure that could not start is shown in plain words and retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/disk-usage" ? (fail ? INTERNAL : MEASURED) : undefined));
  await openScreen(page, "/files?view=space", "Files");
  await page.getByRole("button", { name: "Measure" }).click();
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(page.getByText("Sizes in /user")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a measure that failed on the PS4 says which folder it couldn't read", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/disk-usage"
      ? {
          body: {
            id: "du3", kind: "disk_usage", path: "/user", state: "failed", error: "helper went away",
            dirs_scanned: 0, files: 0, bytes: 0, skipped: 0, elapsed_ms: 10,
          },
        }
      : undefined,
  );
  await openScreen(page, "/files?view=space", "Files");
  await page.getByRole("button", { name: "Measure" }).click();
  await expect(page.getByText("Couldn't read /user")).toBeVisible();
  await expect(page.getByRole("alert")).toContainText("Details: helper went away");
  expect(errors).toEqual([]);
});
