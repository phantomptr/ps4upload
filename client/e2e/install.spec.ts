// Install in a real browser, against the made-up engine (fixtures/engine.ts): an empty list, a
// finished install cleared, a lost one tried again, an install stopped after asking, a file that
// is not a package, and a queue that could not be read. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const item = (p: Record<string, unknown>) => ({
  console: TEST_PS4.addr,
  addr: TEST_PS4.addr,
  kind: "install",
  runs: 1,
  added_at_ms: 1,
  ...p,
});

test("Upload & Install asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("an empty list says how to add packages", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByText("Nothing to install yet")).toBeVisible();
  await expect(page.getByText("Keep this app open and the PS4 on until each install finishes.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a finished install links to Games, and Clear finished takes it off the engine's queue", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: string[] = [];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push(path);
    if (path === "/api/queue")
      return {
        body: {
          items: [item({ id: "q1", label: "Done.pkg", status: "done", request: { src: "/pc/Done.pkg" }, info: { type: "PS4GD", size: 2048 } })],
          consoles: [],
        },
      };
    if (path === "/api/queue/q1/remove") return { body: { ok: true } };
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByText("Done.pkg", { exact: true })).toBeVisible();
  await expect(page.getByText("Nothing installing right now.")).toBeVisible();
  await expect(page.getByRole("link", { name: "Open Games" })).toBeVisible();
  await page.getByRole("button", { name: "Clear finished" }).click();
  await expect.poll(() => posted).toContain("/api/queue/q1/remove");
  expect(errors).toEqual([]);
});

test("a lost install says what happened, offers its fixes, and Try again puts it back in line", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: string[] = [];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push(path);
    if (path === "/api/queue")
      return {
        body: {
          items: [item({ id: "q2", label: "Lost.pkg", status: "failed", code: "install_lost", request: { src: "/pc/Lost.pkg" } })],
          consoles: [],
        },
      };
    if (path === "/api/queue/q2/resume") return { body: { ok: true } };
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByRole("alert").filter({ hasText: "Lost track of this install" })).toBeVisible();
  const fixes = page.getByTestId("install-fixes");
  await expect(fixes.getByRole("button", { name: "Check Games" })).toBeVisible();
  await expect(fixes.getByRole("link", { name: "What does this mean?" })).toBeVisible();
  await fixes.getByRole("button", { name: "Try installing Lost.pkg again" }).click();
  await expect.poll(() => posted).toContain("/api/queue/q2/resume");
  // Removing it from the list asks the engine too.
  await page.getByRole("button", { name: "Remove Lost.pkg from the list" }).click();
  await expect.poll(() => posted).toContain("/api/queue/q2/remove");
  expect(errors).toEqual([]);
});

test("an install under way is stopped after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let cancelled: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/queue")
      return {
        body: {
          items: [
            item({
              id: "q3",
              label: "Big.pkg",
              status: "running",
              phase: "installing",
              job: "7",
              request: { src: "/pc/Big.pkg" },
              info: { type: "PS4GD", size: 1000 },
              progress: { transferred: 250, length: 1000 },
            }),
          ],
          consoles: [{ console: TEST_PS4.addr, state: "running" }],
        },
      };
    if (path === "/api/ps4/install/cancel") {
      cancelled = bodyOf(req);
      return { body: { ok: true, task: 7, unregistered: true } };
    }
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByText("Installing or waiting: 1")).toBeVisible();
  await expect(page.getByText("250 B / 1000 B (25%)")).toBeVisible();
  await page.getByRole("button", { name: "Stop installing Big.pkg" }).click();
  const dialog = page.getByRole("dialog", { name: "Stop installing Big.pkg?" });
  await dialog.getByRole("button", { name: "Stop install" }).click();
  await expect(page.getByText("Stopped: this install was cancelled.")).toBeVisible();
  expect(cancelled).toMatchObject({ addr: TEST_PS4.addr, task: 7 });
  expect(errors).toEqual([]);
});

test("what is not a package is uploaded, into the folder asked for", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  const asked = await mockEngine(page, (path, req) => {
    if (path !== "/api/transfers" || req.method() !== "POST") return undefined;
    sent = bodyOf(req);
    return { body: { id: "t1" } };
  });
  await openScreen(page, "/send", "Upload & Install");
  await page.getByText("Or type a path on the engine's computer").click();
  await page.getByPlaceholder("Full path of a file or folder").fill("/pc/readme.txt");
  await page.getByTestId("install-drop-zone").getByRole("button", { name: "Add to the list" }).click();
  const dialog = page.getByRole("dialog", { name: "Upload" });
  await expect(dialog.getByText("readme.txt", { exact: true })).toBeVisible();
  // Not an archive: nothing to extract.
  await expect(dialog.getByRole("button", { name: "Extract here" })).toHaveCount(0);
  await dialog.getByTestId("send-dest").fill("/data/notes");
  await dialog.getByRole("button", { name: "Upload here" }).click();
  await expect(page.getByText("Uploads added: 1.")).toBeVisible();
  expect(sent).toMatchObject({ src: "/pc/readme.txt", dest: "/data/notes" });
  expect(asked).not.toContain("/api/ps4/install/preflight");
  expect(errors).toEqual([]);
});

test("a change the engine's queue refused is said in plain words, and the list stays", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/queue")
      return { body: { items: [item({ id: "q1", label: "Done.pkg", status: "done", request: { src: "/pc/Done.pkg" } })], consoles: [] } };
    if (path === "/api/queue/q1/remove") return INTERNAL;
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  await page.getByRole("button", { name: "Remove Done.pkg from the list" }).click();
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  await expect(page.getByText("Done.pkg", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});
