// Install in a real browser, against the made-up engine (fixtures/engine.ts): an empty list, a
// finished install cleared, a lost one tried again, an install stopped after asking, a file that
// is not a package, and a queue that could not be read. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, stagedNames, watchErrors } from "./fixtures/engine";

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

test("a slow install says why, and takes it back when that no longer holds", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let lately: unknown = { bytes_per_sec: 20_000_000, reading: true };
  await mockEngine(page, (path) => {
    if (path !== "/api/queue") return undefined;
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
            progress: { transferred: 250, length: 1000, lately },
          }),
        ],
        consoles: [{ console: TEST_PS4.addr, state: "running" }],
      },
    };
  });
  await openScreen(page, "/send", "Upload & Install");
  const why = page.getByTestId("install-slow");
  await expect(why).toContainText("Reading the package on this computer is what holds it back");
  lately = { bytes_per_sec: 11_000_000, reading: false };
  await expect(why).toContainText("all a 100 Mbit connection can carry", { timeout: 20_000 });
  lately = null;
  await expect(why).toHaveCount(0, { timeout: 20_000 });
  await expect(page.getByText("250 B / 1000 B (25%)")).toBeVisible();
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

test("packages already on the PS4 are listed, installed from there, and deleted after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const added: Record<string, unknown>[] = [];
  const deleted: Record<string, unknown>[] = [];
  const pkg = (path: string, drive: string, o: Record<string, unknown>) => ({
    path,
    drive,
    file: path.split("/").pop(),
    size: 1 << 30,
    title_id: "CUSA33878",
    content_id: path,
    version: "01.00",
    on_ps4: "not_installed",
    ...o,
  });
  let packages = [
    pkg("/mnt/usb0/games/re2.pkg", "/mnt/usb0", { kind: "game", title: "Resident Evil 2" }),
    pkg("/data/pkg/re2-patch.pkg", "/data", { kind: "update", version: "01.04", on_ps4: "needs_game" }),
  ];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/packages") return { body: { packages, truncated: false } };
    if (path === "/api/queue" && req.method() === "POST") {
      added.push(bodyOf(req));
      return { body: item({ id: "q1", status: "queued", label: "re2.pkg", request: { path: "/mnt/usb0/games/re2.pkg" } }) };
    }
    if (path === "/api/ps4/fs/delete") {
      deleted.push(bodyOf(req));
      packages = packages.slice(0, 1);
      return { body: { job: "j1" } };
    }
    if (path === "/api/ps4/jobs") return { body: { jobs: [] } };
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  await page.getByRole("button", { name: /Already on the PS4/ }).click();
  const group = page.getByTestId("onps4-group");
  await expect(group).toContainText("Resident Evil 2");
  await expect(group).toContainText("/mnt/usb0");
  // An update waits for its game: on its own it can't be installed, with the game it can.
  await expect(group.getByRole("button", { name: "Install re2-patch.pkg" })).toBeDisabled();
  await group.getByRole("button", { name: "Install re2.pkg" }).click();
  await expect.poll(() => added.length).toBe(1);
  expect(JSON.stringify(added[0])).toContain("/mnt/usb0/games/re2.pkg");

  // Clear all asks, and takes only the copies on the PS4 itself, never what is on the drive.
  await page.getByTestId("fold-send-on-ps4").getByRole("button", { name: "Clear all" }).click();
  const ask = page.getByRole("alertdialog", { name: "Delete re2-patch.pkg" });
  await expect(ask.getByText("/data/pkg/re2-patch.pkg")).toBeVisible();
  await expect(ask.getByText("/mnt/usb0/games/re2.pkg")).toHaveCount(0);
  await ask.getByRole("button", { name: "Delete" }).click();
  await expect(group.getByText("re2-patch.pkg")).toHaveCount(0);
  expect(deleted).toEqual([{ addr: "192.0.2.10", path: "/data/pkg/re2-patch.pkg" }]);
  expect(errors).toEqual([]);
});

test("several files are reviewed before anything starts", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const sent: Record<string, unknown>[] = [];
  const at = (name: string) => `/stage/u1/${name}`;
  await mockEngine(page, (path, req) => {
    if (path === "/api/upload/stage")
      return { body: { upload_id: "u1", files: stagedNames(req).map((n) => ({ path: at(n) })), root: null } };
    if (path === "/api/local/list")
      return { body: { path: "/stage/u1", entries: [{ name: "note.txt", kind: "file", size: 2048, mtime: 1 }], truncated: false } };
    if (path === "/api/ps4/fs/list")
      return { body: { path: "/data", entries: [{ name: "note.txt", kind: "file", size: 1, mtime: 1 }], more: false } };
    if (path === "/api/transfers" && req.method() === "POST") {
      sent.push(bodyOf(req));
      return { body: { id: `t${sent.length}` } };
    }
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  await page
    .getByTestId("browser-pick")
    .locator("input[type=file]")
    .first()
    .setInputFiles(["game.pkg", "mods.zip", "note.txt"].map((name) => ({ name, mimeType: "application/octet-stream", buffer: Buffer.from("x") })));
  const review = page.getByTestId("batch-review");
  await expect(review.getByRole("heading", { name: "3 sources" })).toBeVisible();
  // What each one is, and what is in the folder already.
  await expect(review.getByText("PS4 package (.pkg)")).toBeVisible();
  await expect(review.getByText("Already in this folder: you are asked before it is replaced.")).toBeVisible();
  await expect(review.getByTestId("batch-start")).toHaveText("Stream & install 1");
  // Left out, and sent as it is: two uploads, nothing installed or unpacked.
  await review.getByRole("checkbox", { name: "Include game.pkg" }).uncheck();
  await review.getByRole("radiogroup", { name: "mods.zip" }).getByRole("radio", { name: "Send as it is" }).click();
  await expect(review.getByTestId("batch-start")).toHaveText("Upload 2 now");
  expect(sent).toEqual([]);
  await review.getByTestId("batch-start").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Leave these out" }).click();
  await expect.poll(() => sent.length).toBe(1);
  expect(sent[0]).toMatchObject({ addr: TEST_PS4.addr, src: at("mods.zip"), dest: "/data" });
  await expect(review).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the queue stops, starts again, moves a waiting package and is cleared after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: { path: string; body: Record<string, unknown> }[] = [];
  let paused = false;
  let gone = false;
  await mockEngine(page, (path, req) => {
    if (path === "/api/queue" && req.method() === "GET") {
      const status = paused ? "paused" : "queued";
      const items = gone
        ? []
        : [
            item({ id: "run", status: "running", phase: "installing", label: "run.pkg", request: { path: "/data/run.pkg" } }),
            item({ id: "a", status, label: "a.pkg", position: 0, request: { path: "/data/a.pkg" } }),
            item({ id: "b", status, label: "b.pkg", position: 1, request: { path: "/data/b.pkg" } }),
          ];
      return { body: { items, consoles: [] } };
    }
    const m = /^\/api\/queue\/(\w+)\/(\w+)$/.exec(path);
    if (!m) return undefined;
    posted.push({ path, body: bodyOf(req) });
    if (m[2] === "pause") paused = true;
    if (m[2] === "resume") paused = false;
    if (m[2] === "remove") gone = true;
    return { body: { ok: true } };
  });
  await openScreen(page, "/send", "Upload & Install");
  const bar = page.getByTestId("queue-controls");
  await expect(bar).toContainText("1 in progress");
  await expect(bar).toContainText("2 waiting");
  await page.getByRole("button", { name: "Move down: a.pkg" }).click();
  await expect.poll(() => posted.map((p) => p.path)).toEqual(["/api/queue/a/move"]);
  expect(posted[0].body).toMatchObject({ position: 1 });

  // Stop pauses what waits; the install that runs goes on.
  await bar.getByRole("button", { name: "Stop queue" }).click();
  await expect(bar.getByRole("button", { name: "Start queue" })).toBeVisible();
  expect(posted.slice(1).map((p) => p.path)).toEqual(["/api/queue/a/pause", "/api/queue/b/pause"]);
  await bar.getByRole("button", { name: "Start queue" }).click();
  await expect(bar.getByRole("button", { name: "Start queue" })).toHaveCount(0);

  await bar.getByRole("button", { name: "Clear all" }).click();
  const ask = page.getByRole("alertdialog", { name: "Clear the queue?" });
  await expect(ask).toContainText("2 items will be removed");
  await ask.getByRole("button", { name: "Clear all" }).click();
  await expect.poll(() => posted.filter((p) => p.path.endsWith("/remove")).map((p) => p.path)).toEqual(["/api/queue/a/remove", "/api/queue/b/remove"]);
  expect(errors).toEqual([]);
});
