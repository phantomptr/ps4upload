// A button that did not work says so itself. It used to be shown as if the list above it could not
// be read, with a Retry that only read the list again; a package that stayed said nothing at all.
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole } from "./fixtures/engine";

const BUSY = { status: 409, body: { error: "another job runs", reason: "busy" } };

/** The one message: it names the button, gives the reason, and has no Retry. */
async function saysItFailed(page: Page, action: string) {
  const card = page.getByRole("alert").filter({ hasText: `“${action}” didn't work.` });
  await expect(card).toBeVisible();
  await expect(card).toContainText("The PS4 is busy. Try again in a moment.");
  await expect(card.getByRole("button", { name: "Retry" })).toHaveCount(0);
  await card.getByRole("button", { name: "Dismiss" }).click();
  await expect(card).toHaveCount(0);
}

test("Accounts: an Undo that failed, with the users still listed", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/users/backups")
      return { body: { backups: [{ name: "b.json", slot: 1, user: "Player", taken_unix_ms: 1765000000000, account_id_written: "0123456789abcdef", before: { account_id: null } }] } };
    return path === "/api/ps4/users/restore" ? BUSY : undefined;
  });
  await openScreen(page, "/accounts", "Accounts");
  await page.getByRole("button", { name: "Undo" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Undo" }).click();
  await saysItFailed(page, "Undo");
  await expect(page.getByText("Slot 1", { exact: true })).toBeVisible();
});

test("Snapshots: a Restore that failed", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/backup/list") return { body: { snapshots: [{ tag: "keep", timestamp: 1765000000, files: 2, bytes: 12288 }] } };
    return path === "/api/ps4/backup/restore" ? BUSY : undefined;
  });
  await page.goto("/#/files?view=snapshots");
  await page.getByTestId("snapshot-row").getByRole("button", { name: "Restore: keep" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Restore", exact: true }).click();
  await saysItFailed(page, "Restore");
});

test("Logs: a level of detail the helper did not take", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path, req) => (path === "/api/ps4/log-level" ? (req.method() === "POST" ? BUSY : { body: { level: 3, until_s: 0 } }) : undefined));
  await page.goto("/#/tasks?tab=logs");
  await page.getByRole("tab", { name: "Helper messages" }).click();
  const choice = page.getByRole("combobox", { name: /^Detail/ });
  await choice.selectOption("4");
  await saysItFailed(page, "Detail");
});

test("Activity: a missed automation that did not start stays listed", async ({ page }) => {
  await seedConsole(page);
  const task = { id: "s1", label: "Nightly", action: "cleanup_scan", addr: "192.0.2.10", repeat: "daily", time: "03:00", weekdays: [], enabled: true, running: false, next_ms: 1767229200000, missed_ms: 1767139200000 };
  await mockEngine(page, (path) => {
    if (path === "/api/schedules") return { body: { tz_offset_min: 0, tasks: [task] } };
    return path === "/api/schedules/s1/run" ? BUSY : undefined;
  });
  await page.goto("/#/tasks?view=history");
  await page.getByTestId("missed-schedules").getByRole("button", { name: "Run now" }).click();
  await saysItFailed(page, "Run now");
  await expect(page.getByTestId("missed-schedules")).toContainText("Nightly");
});

test("Upload & Install: a package that could not be deleted", async ({ page }) => {
  await seedConsole(page);
  const packages = [{ path: "/data/pkg/game.pkg", drive: "/data", file: "game.pkg", size: 1 << 30, title_id: "CUSA00001", content_id: "x", version: "01.00", kind: "game", title: "Game", on_ps4: "not_installed" }];
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/packages") return { body: { packages, truncated: false } };
    return path === "/api/ps4/fs/delete" ? BUSY : undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  await page.getByRole("button", { name: /Already on the PS4/ }).click();
  await page.getByTestId("fold-send-on-ps4").getByRole("button", { name: "Clear all" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete" }).click();
  await saysItFailed(page, "Delete");
});

test("Save Data: a backup now that failed is still said after the next look", async ({ page }) => {
  await seedConsole(page);
  let run = 0;
  let looks = 0;
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves/auto/run") {
      run++;
      return BUSY;
    }
    if (path === "/api/ps4/saves/auto") {
      looks++;
      return { body: { settings: { enabled: true, consoles: ["192.0.2.10"] }, dir: "/srv/saves", consoles: [{ addr: "192.0.2.10", running: false }] } };
    }
    return undefined;
  });
  await page.goto("/#/saves");
  await page.getByRole("button", { name: "Back up changed saves now" }).click();
  await expect.poll(() => run).toBe(1);
  const said = page.getByRole("alert").filter({ hasText: "The PS4 is busy. Try again in a moment." });
  await expect(said).toBeVisible();
  const seen = looks;
  await expect.poll(() => looks, { timeout: 20_000 }).toBeGreaterThan(seen + 1);
  await expect(said).toBeVisible();
});
