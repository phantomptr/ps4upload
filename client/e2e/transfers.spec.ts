// Activity & Logs › Tasks › Now (the uploads) in a real browser, against the made-up engine
// (fixtures/engine.ts): no uploads, a finished and a failed one, Retry and Cancel, and an engine
// that stopped answering. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const TITLE = "Activity & Logs";
const base = { addr: TEST_PS4.addr, dest: "/data/pkg", files_done: 0, files_total: 1, speed_bps: 0 };

test("no uploads yet: Now says how to start one and links to Files", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/transfers", TITLE);
  await expect(page.getByText("No uploads yet")).toBeVisible();
  await page.getByRole("link", { name: "Open Files" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Files", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a finished and a failed upload: the failure in plain words, and Retry asks the engine", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: string[] = [];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push(path);
    if (path === "/api/transfers")
      return {
        body: {
          transfers: [
            { ...base, id: "t1", src: "/pc/done.pkg", state: "done", bytes_done: 4096, bytes_total: 4096 },
            { ...base, id: "t2", src: "/pc/broken.pkg", state: "failed", bytes_done: 1024, bytes_total: 4096, error: "No space left on device", reason: "no_room" },
          ],
        },
      };
    if (path === "/api/transfers/t2/retry") return { body: { ok: true } };
    return undefined;
  });
  await openScreen(page, "/transfers", TITLE);
  await expect(page.getByText("done.pkg", { exact: true })).toBeVisible();
  await expect(page.getByText("broken.pkg", { exact: true })).toBeVisible();
  await expect(page.getByText(`To ${TEST_PS4.name}`, { exact: false }).first()).toBeVisible();
  await expect(page.getByText("Nothing uploading right now.")).toBeVisible();
  await expect(page.getByText("Retry continues from what is already on the PS4.")).toBeVisible();
  await page.getByRole("button", { name: "Retry" }).click();
  await expect.poll(() => posted).toContain("/api/transfers/t2/retry");
  expect(errors).toEqual([]);
});

test("an upload whose files changed meanwhile says which, and sends it again", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: { path: string; body: unknown }[] = [];
  const over = { ...base, state: "done", bytes_done: 4096, bytes_total: 4096 };
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST" && path === "/api/transfers") {
      posted.push({ path, body: req.postDataJSON() });
      return { body: { id: "t9" } };
    }
    if (path === "/api/transfers")
      return {
        body: {
          transfers: [
            { ...over, id: "t1", src: "/pc/calm.pkg", changed_count: 0, changed_files: [] },
            { ...over, id: "t2", src: "/pc/Game", changed_count: 5, changed_files: ["a.bin", "b.bin", "c.bin", "d.bin", "e.bin"] },
            { ...over, id: "t3", src: "/pc/files.tar", archive: "tar", changed_count: 1, changed_files: ["x.bin"] },
          ],
        },
      };
    return undefined;
  });
  await openScreen(page, "/transfers", TITLE);
  const notes = page.getByTestId("changed-files");
  await expect(notes).toHaveCount(2);
  // Newest first.
  await expect(notes.last()).toContainText("(5): a.bin, b.bin, c.bin +2.");
  // An archive says it, without the button.
  await expect(page.getByRole("button", { name: "Send again" })).toHaveCount(1);
  await page.getByRole("button", { name: "Send again" }).click();
  await expect.poll(() => posted.length).toBe(1);
  expect(posted[0].body).toMatchObject({ src: "/pc/Game", dest: "/data/pkg" });
  expect(errors).toEqual([]);
});

test("damaged data that was sent again is said, and why an upload gave up on it", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const bad = { ...base, bytes_done: 4096, bytes_total: 8192, damaged_blocks: 9 };
  await mockEngine(page, (path) =>
    path === "/api/transfers"
      ? {
          body: {
            transfers: [
              { ...base, id: "t1", src: "/pc/calm.pkg", state: "done", damaged_blocks: 0, files_restarted: 0 },
              { ...base, id: "t2", src: "/pc/some.pkg", state: "done", damaged_blocks: 3, files_restarted: 0 },
              { ...bad, id: "t3", src: "/pc/file.pkg", state: "running", files_restarted: 1 },
              { ...bad, id: "t4", src: "/pc/bad.pkg", state: "failed", reason: "damaged", error: "bad.pkg was damaged" },
            ],
          },
        }
      : undefined,
  );
  await openScreen(page, "/transfers", TITLE);
  const lines = page.getByTestId("damaged-line");
  await expect(lines).toHaveCount(2);
  await expect(lines.filter({ hasText: "sent again: 3.00 MiB" })).toHaveCount(1);
  await expect(lines.filter({ hasText: "sent again from the start" })).toHaveCount(1);
  await expect(page.getByText("damaged on the way between this computer and the PS4", { exact: false })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a running upload is counted and can be cancelled", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: string[] = [];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push(path);
    if (path === "/api/transfers")
      return { body: { transfers: [{ ...base, id: "t5", src: "/pc/big.pkg", state: "running", bytes_done: 1_048_576, bytes_total: 4_194_304, speed_bps: 1_000_000 }] } };
    if (path === "/api/transfers/t5/cancel") return { body: { ok: true } };
    return undefined;
  });
  await openScreen(page, "/transfers", TITLE);
  await expect(page.getByText("Uploading: 1", { exact: false })).toBeVisible();
  await expect(page.getByRole("progressbar", { name: "big.pkg" })).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect.poll(() => posted).toContain("/api/transfers/t5/cancel");
  expect(errors).toEqual([]);
});

test("an engine that fails to list the uploads is said so", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/transfers" ? INTERNAL : undefined));
  await openScreen(page, "/transfers", TITLE);
  await expect(page.getByRole("main").getByRole("alert").first()).toBeVisible();
  await expect(page.getByText("No uploads yet")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("Clear finished takes the uploads that are over off the list, and a failed one stays", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  // The engine counts its ids again when it starts: the same id is then another upload.
  let job = "aa";
  await mockEngine(page, (path) =>
    path === "/api/transfers"
      ? {
          body: {
            transfers: [
              { ...base, id: "t1", job_id: job, src: "/pc/done.pkg", state: "done", bytes_done: 4096, bytes_total: 4096 },
              { ...base, id: "t2", job_id: "cc", src: "/pc/broken.pkg", state: "failed", bytes_done: 1024, bytes_total: 4096, error: "x", reason: "no_room" },
            ],
          },
        }
      : undefined,
  );
  await openScreen(page, "/transfers", TITLE);
  await page.getByTestId("transfers-clear").click();
  await expect(page.getByText("done.pkg", { exact: true })).toHaveCount(0);
  await expect(page.getByText("broken.pkg", { exact: true })).toBeVisible();
  await page.reload();
  await expect(page.getByText("broken.pkg", { exact: true })).toBeVisible();
  await expect(page.getByText("done.pkg", { exact: true })).toHaveCount(0);
  job = "bb";
  await expect(page.getByText("done.pkg", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a running upload says what holds it back and splits its time left", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/transfers")
      return {
        body: {
          transfers: [
            {
              ...base,
              id: "t7",
              src: "/pc/game",
              state: "running",
              bytes_done: 1_000_000,
              bytes_sent: 2_000_000,
              bytes_total: 10_000_000,
              speed_bps: 1_000_000,
              written_bps: 500_000,
              bottleneck: "disk",
            },
          ],
        },
      };
    return undefined;
  });
  await openScreen(page, "/transfers", TITLE);
  await expect(page.getByTestId("bottleneck-line")).toHaveText("Limited by: console disk");
  const eta = page.getByTestId("eta-breakdown");
  await expect(eta).toContainText("Transfer");
  await expect(eta).toContainText("PS4 commit");
  await expect(eta).toContainText("Total");
  expect(errors).toEqual([]);
});

test("a copy another device runs can be taken over from Tasks", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: { path: string; body: unknown }[] = [];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push({ path, body: req.postDataJSON() });
    if (path === "/api/transfers") return { body: { transfers: [] } };
    if (path === "/api/transfers/remote")
      return {
        body: {
          supported: true,
          sends: [
            {
              tx_id: "0123456789abcdef0123456789abcdef",
              from: "192.0.2.11:9130",
              to: TEST_PS4.addr,
              src: "/data/games/Big Game",
              dest: "/data/games",
              owner_name: "Kitchen phone",
              mine: false,
              class: "running_elsewhere",
              bytes_done: 1024,
              bytes_total: 4096,
              updated_ms: 1,
              can_take_over: true,
              can_watch: false,
            },
          ],
        },
      };
    if (path === "/api/ps4/fs/copy-to") return { body: { id: "t9" } };
    return undefined;
  });
  await openScreen(page, "/transfers", TITLE);
  const row = page.getByTestId("remote-send");
  await expect(row).toContainText("Big Game");
  await expect(row).toContainText("Running on Kitchen phone");
  await page.getByTestId("remote-send-take").click();
  await expect
    .poll(() => posted.find((p) => p.path === "/api/ps4/fs/copy-to")?.body)
    .toMatchObject({ addr: "192.0.2.11:9130", to: TEST_PS4.addr, job_id: "0123456789abcdef0123456789abcdef", adopt: "take" });
  expect(errors).toEqual([]);
});
