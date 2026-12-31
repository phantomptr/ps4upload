// Upload & Install in a browser: files, folders or a mix dropped anywhere on the page, or a folder
// picked, are sent to the engine with their subfolders and land on the list; nothing starts.
// The drops are the browser's own, of real files and folders on disk.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, test, type Page, type TestInfo } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, stagedNames, watchErrors } from "./fixtures/engine";

/** The engine's staging area as the page sees it. `refuse` answers the size with "no room";
 *  `fail` the nth file with an error; `hang` never answers it (a folder's files come in any order). */
async function stagingEngine(page: Page, how: { refuse?: boolean; fail?: number; hang?: number } = {}) {
  const seen = { totals: [] as string[], staged: [] as string[], removed: [] as string[], asked: 0, started: 0 };
  let made = 0;
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST" && (path === "/api/transfers" || path === "/api/queue")) seen.started++;
    return undefined;
  });
  await page.route(
    (url) => url.pathname.startsWith("/api/upload/stage"),
    async (route) => {
      const req = route.request();
      const url = new URL(req.url());
      const answer = (status: number, body: unknown) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
      if (req.method() === "DELETE") {
        seen.removed.push(url.pathname.split("/").pop()!);
        return answer(200, { removed: true });
      }
      const total = url.searchParams.get("total_bytes");
      if (total !== null) {
        seen.totals.push(total);
        if (how.refuse) return answer(507, { error: "no room", reason: "no_space", need: 90 * 2 ** 30, free: 12 * 2 ** 30 });
        return answer(200, { upload_id: `up${made++}`, files: [], root: null });
      }
      const [name] = stagedNames(req);
      seen.asked++;
      if (seen.asked === how.hang) return;
      if (seen.asked === how.fail) return answer(500, { error: "could not write the file", reason: "internal" });
      const id = url.searchParams.get("upload_id") ?? `up${made++}`;
      const rel = url.searchParams.get("relpath");
      seen.staged.push(`${id}/${rel ?? name}`);
      return answer(200, { upload_id: id, files: [{ path: `/up/${id}/${rel ?? name}` }], root: rel ? `/up/${id}/${rel.split("/")[0]}` : null });
    },
  );
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByRole("button", { name: "Choose a folder", exact: true })).toBeVisible();
  return seen;
}

/** Files on disk (`Game/empty/`: a folder with nothing in it); the paths of the top ones. */
function onDisk(info: TestInfo, paths: string[]): string[] {
  const base = info.outputPath("pc");
  for (const p of paths) {
    const at = join(base, p);
    mkdirSync(p.endsWith("/") ? at : dirname(at), { recursive: true });
    if (!p.endsWith("/")) writeFileSync(at, "x");
  }
  return [...new Set(paths.map((p) => p.split("/")[0]))].map((p) => join(base, p));
}

/** Dropped on the page's title, far from the box with the buttons. */
async function drop(page: Page, files: string[]): Promise<void> {
  const box = (await page.getByRole("heading", { name: "Upload & Install", level: 1 }).boundingBox())!;
  const cdp = await page.context().newCDPSession(page);
  const at = { x: box.x + 5, y: box.y + 5, data: { items: [], files, dragOperationsMask: 1 } };
  await cdp.send("Input.dispatchDragEvent", { type: "dragEnter", ...at });
  await cdp.send("Input.dispatchDragEvent", { type: "dragOver", ...at });
  await cdp.send("Input.dispatchDragEvent", { type: "drop", ...at });
}

const row = (page: Page, name: string) => page.getByTestId("batch-review").getByRole("checkbox", { name: `Include ${name}`, exact: true });

test("a folder dropped anywhere on the page keeps its subfolders", async ({ page }, info) => {
  const { errors } = watchErrors(page);
  const seen = await stagingEngine(page);
  await drop(page, onDisk(info, ["Game/eboot.bin", "Game/sce_sys/param.sfo", "Game/sce_sys/about/right.sprx", "Game/empty/"]));
  const dialog = page.getByRole("dialog", { name: "Upload" });
  await expect(dialog.getByTitle("/up/up0/Game")).toBeVisible();
  expect([...seen.staged].sort()).toEqual(["up0/Game/eboot.bin", "up0/Game/sce_sys/about/right.sprx", "up0/Game/sce_sys/param.sfo"]);
  expect(seen.totals).toEqual(["3"]);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByText("Empty folders were left out: a browser can't send them.")).toBeVisible();
  expect(seen.started).toBe(0);
  expect(errors).toEqual([]);
});

test("a mix of files and folders is one list", async ({ page }, info) => {
  const { errors } = watchErrors(page);
  const seen = await stagingEngine(page);
  await drop(page, onDisk(info, ["notes.txt", "Game/a.bin", "Mods/deep/b.bin"]));
  for (const name of ["notes.txt", "Game", "Mods"]) await expect(row(page, name)).toBeChecked();
  expect(seen.staged).toEqual(["up0/notes.txt", "up1/Game/a.bin", "up2/Mods/deep/b.bin"]);
  await expect(page.getByText("Empty folders were left out", { exact: false })).toHaveCount(0);
  expect(seen.started).toBe(0);
  expect(errors).toEqual([]);
});

test("the folder button sends the folder with its subfolders", async ({ page }, info) => {
  const seen = await stagingEngine(page);
  const [dir] = onDisk(info, ["Game/eboot.bin", "Game/sce_sys/param.sfo"]);
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Choose a folder", exact: true }).click();
  await (await chooser).setFiles(dir);
  await expect(page.getByRole("dialog", { name: "Upload" }).getByTitle("/up/up0/Game")).toBeVisible();
  expect([...seen.staged].sort()).toEqual(["up0/Game/eboot.bin", "up0/Game/sce_sys/param.sfo"]);
});

test("an engine without the room says so before the first file", async ({ page }, info) => {
  const seen = await stagingEngine(page, { refuse: true });
  await drop(page, onDisk(info, ["loose.bin", "Game/a.bin"]));
  await expect(page.getByRole("alert").filter({ hasText: "90.0 GiB needed, 12.0 GiB free" })).toBeVisible();
  expect(seen.totals).toEqual(["2"]);
  expect(seen.asked).toBe(0);
  await expect(page.getByTestId("batch-review")).toHaveCount(0);
});

test("when a file fails, what arrived whole is on the list and the half folder is removed", async ({ page }, info) => {
  const seen = await stagingEngine(page, { fail: 3 });
  await drop(page, onDisk(info, ["loose.bin", "Half/a.bin", "Half/b.bin"]));
  await expect(row(page, "loose.bin")).toBeChecked();
  await expect(page.getByTestId("browser-pick").getByRole("alert")).toBeVisible();
  await expect(row(page, "Half")).toHaveCount(0);
  expect(seen.removed).toEqual(["up1"]);
});

test("a cancel keeps what arrived whole and removes the half folder", async ({ page }, info) => {
  const seen = await stagingEngine(page, { hang: 3 });
  await drop(page, onDisk(info, ["loose.bin", "Half/a.bin", "Half/b.bin"]));
  await expect.poll(() => seen.asked).toBe(3);
  // Dropped meanwhile: not taken.
  await drop(page, onDisk(info, ["later.bin"]));
  await page.getByTestId("browser-pick").getByRole("button", { name: "Cancel" }).click();
  await expect(row(page, "loose.bin")).toBeChecked();
  await expect.poll(() => seen.removed).toEqual(["up1"]);
  await expect(page.getByRole("button", { name: "Choose a folder", exact: true })).toBeEnabled();
  await expect(page.getByTestId("browser-pick").getByRole("alert")).toHaveCount(0);
  expect(seen.totals).toEqual(["3"]);
});

test("sending goes on while another page is open", async ({ page }, info) => {
  const seen = await stagingEngine(page, { hang: 3 });
  await drop(page, onDisk(info, ["loose.bin", "Half/a.bin", "Half/b.bin"]));
  await expect.poll(() => seen.asked).toBe(3);
  await openScreen(page, "/home", "Home");
  await openScreen(page, "/send", "Upload & Install");
  await page.getByTestId("browser-pick").getByRole("button", { name: "Cancel" }).click();
  await expect(row(page, "loose.bin")).toBeChecked();
});

test("a drop under an open window is not taken", async ({ page }, info) => {
  const seen = await stagingEngine(page);
  await drop(page, onDisk(info, ["one.bin"]));
  await expect(page.getByRole("dialog", { name: "Upload" })).toBeVisible();
  await drop(page, onDisk(info, ["two.bin"]));
  await page.waitForTimeout(300);
  expect(seen.totals).toEqual(["1"]);
  await expect(page).toHaveURL(/#\/send/);
});

test("hundreds of files are drawn a part at a time", async ({ page }, info) => {
  const seen = await stagingEngine(page);
  const names = Array.from({ length: 250 }, (_, i) => `f${String(i).padStart(3, "0")}.bin`);
  await drop(page, onDisk(info, names));
  const review = page.getByTestId("batch-review");
  await expect(review.getByRole("heading", { name: "250 sources" })).toBeVisible({ timeout: 40_000 });
  expect(seen.staged).toHaveLength(250);
  await expect(review.getByRole("checkbox")).toHaveCount(100);
  await review.getByRole("button", { name: "Show more (150 left)" }).click();
  await expect(review.getByRole("checkbox")).toHaveCount(200);
  await review.getByRole("button", { name: "Show more (50 left)" }).click();
  await expect(review.getByRole("checkbox")).toHaveCount(250);
  await expect(review.getByTestId("batch-show-more")).toHaveCount(0);
});

test("a browser that can't pick folders shows no button for it", async ({ browser }) => {
  const phone = await browser.newContext({ userAgent: "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36" });
  const page = await phone.newPage();
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByRole("button", { name: "Choose files" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Choose a folder", exact: true })).toHaveCount(0);
  await phone.close();
});
