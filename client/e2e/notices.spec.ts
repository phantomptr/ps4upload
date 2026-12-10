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
