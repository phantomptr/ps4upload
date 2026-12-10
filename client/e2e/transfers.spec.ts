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
