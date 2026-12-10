// Messages in the corner and the bell's list, against a made-up engine (fixtures/engine.ts).
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

/** Five uploads that were running when the page was last open, each followed through its own
 *  engine upload, which the engine now reports done: five job messages arrive at once. */
async function seedFiveUploads(page: Page): Promise<void> {
  await page.addInitScript(() => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    const now = Date.now();
    const entries = ["a", "b", "c", "d", "e"].map((n, i) => ({
      id: n,
      kind: "upload",
      label: `game-${n}.pkg`,
      startedAt: now - 10_000 + i,
      endedAt: null,
      outcome: "running",
      transfers: [`t-${n}`],
    }));
    localStorage.setItem("ps4upload.activity.v1", JSON.stringify(entries));
  });
}

const doneTransfers = {
  body: {
    transfers: ["a", "b", "c", "d", "e"].map((n) => ({
      id: `t-${n}`,
      addr: "192.0.2.10",
      state: "done",
      bytes_done: 10,
      bytes_total: 10,
    })),
  },
};

test("five job messages at once: three show, the other two wait their turn and none is lost", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await seedFiveUploads(page);
  await mockEngine(page, (path) => (path === "/api/transfers" ? doneTransfers : undefined));
  await page.goto("/#/home");
  const toasts = page.getByTestId("toast");
  await expect(toasts).toHaveCount(3);
  await expect(toasts.first()).toHaveAttribute("data-tone", "success");
  // A finished upload stays 3 s; then the two that waited come in.
  await expect(toasts).toHaveCount(2, { timeout: 8000 });
  const seen = await toasts.allTextContents();
  expect(seen.join(" ")).toContain("game-d.pkg");
  expect(seen.join(" ")).toContain("game-e.pkg");
  // The close button takes one away at once.
  await toasts.first().getByRole("button", { name: "Dismiss" }).click();
  await expect(toasts).toHaveCount(1);
  await expect(toasts).toHaveCount(0, { timeout: 8000 });
  expect(errors).toEqual([]);
});

test("the bell: shows the newest 8, marks only those read, removes one, clears all; the screen lists the rest", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => {
    if (sessionStorage.getItem("seeded-n")) return;
    sessionStorage.setItem("seeded-n", "1");
    const now = Date.now();
    const list = Array.from({ length: 10 }, (_, i) => ({
      id: `n${i}`,
      ts: now - i * 60_000,
      level: i === 0 ? "error" : "success",
      title: `note-${i}`,
      link: i === 0 ? "/bug-report" : undefined,
      read: false,
    }));
    localStorage.setItem("ps4upload.notifications.v1", JSON.stringify(list));
  });
  await mockEngine(page);
  await page.goto("/#/home");
  const bell = page.getByTestId("inbox-bell").locator("visible=true").first();
  await expect(bell.getByTestId("inbox-badge")).toHaveText("9+");
  await bell.click();
  const panel = page.getByRole("dialog", { name: "Notifications" });
  await expect(panel.getByTestId("notification-row")).toHaveCount(8);
  await expect(panel.getByText("note-9")).toHaveCount(0);
  await expect(panel.getByRole("button", { name: "Report a bug" })).toBeVisible();
  // Only the 8 it shows are read: two stay unread.
  await expect(bell.getByTestId("inbox-badge")).toHaveText("2");
  await panel.getByTestId("notification-row").filter({ hasText: "note-3" }).getByRole("button", { name: "Remove" }).click();
  await expect(panel.getByText("note-3")).toHaveCount(0);
  await expect(panel.getByText("note-8")).toBeVisible();
  // The screen lists them all and marks them read.
  await panel.getByRole("link", { name: "See all" }).click();
  await expect(page.getByTestId("notif-app-list").getByTestId("notification-row")).toHaveCount(9);
  await expect(bell.getByTestId("inbox-badge")).toHaveCount(0);
  // Kept across a reload; Clear all empties it.
  await page.reload();
  await expect(page.getByTestId("notif-app-list").getByTestId("notification-row")).toHaveCount(9);
  await bell.click();
  await panel.getByRole("button", { name: "Clear all" }).click();
  await expect(panel.getByText("Nothing yet")).toBeVisible();
  expect(errors).toEqual([]);
});
