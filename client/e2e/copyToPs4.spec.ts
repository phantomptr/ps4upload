// Files › Copy to another PS4, in a real browser against the made-up engine (fixtures/engine.ts):
// it shows only once another PS4 is saved, names that PS4 before anything starts, never replaces
// without being asked, and the copy shows with the uploads. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

const OTHER = { addr: "192.0.2.20", name: "Bedroom" };
const LIST = {
  path: "/data",
  entries: [
    { name: "Game", kind: "dir", size: 0, mtime: 1765000000 },
    { name: "one.pkg", kind: "file", size: 4096, mtime: 1765000000 },
  ],
  more: false,
};
const CHECK = {
  target: "/data/one.pkg",
  folder: false,
  files: 1,
  bytes: 4096,
  links: 0,
  exists: false,
  replaceable: false,
  free_bytes: 5e9,
  fits: true,
};

async function seedTwo(page: Page) {
  await page.addInitScript(
    (consoles) => localStorage.setItem("ps4upload.consoles.v1", JSON.stringify({ consoles, selected: consoles[0].addr })),
    [TEST_PS4, OTHER],
  );
}

/** Opens /data with the made-up engine; what the copy routes were asked. */
async function openFiles(page: Page, check: Record<string, unknown> = {}, start: Answer = { body: { id: "t1" } }) {
  const sent: { path: string; body: Record<string, unknown> }[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return { body: LIST };
    if (path === "/api/ps4/fs/copy-to/check" || path === "/api/ps4/fs/copy-to") {
      sent.push({ path, body: bodyOf(req) });
      return path.endsWith("/check") ? { body: { ...CHECK, ...check } } : start;
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await expect(page.getByRole("region", { name: "Files in this folder" }).getByText("one.pkg")).toBeVisible();
  return sent;
}

test("with one saved PS4 there is nothing to copy to", async ({ page }) => {
  await seedConsole(page);
  await openFiles(page);
  await page.getByRole("checkbox", { name: /one\.pkg/ }).click();
  await expect(page.getByTestId("files-selection-bar")).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy to another PS4" })).toHaveCount(0);
});

test("it names the other PS4 and what goes there, then starts and shows in Activity", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedTwo(page);
  const sent = await openFiles(page);
  await page.getByRole("checkbox", { name: /one\.pkg/ }).click();
  await page.getByTestId("files-selection-bar").getByRole("button", { name: "Copy to another PS4" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading", { name: "Copy one.pkg to another PS4" })).toBeVisible();
  // Nothing is asked of the engine until then.
  expect(sent).toEqual([]);
  await dialog.getByRole("button", { name: "See what will be copied" }).click();
  await expect(dialog.getByText("to Bedroom (192.0.2.20), into /data?")).toBeVisible();
  await dialog.getByRole("button", { name: "Copy to Bedroom" }).click();
  await expect(page.getByText("Copying to Bedroom. See Activity & Logs for progress.")).toBeVisible();
  expect(sent.map((s) => s.path)).toEqual(["/api/ps4/fs/copy-to/check", "/api/ps4/fs/copy-to"]);
  expect(sent[1].body).toEqual({ addr: TEST_PS4.addr, path: "/data/one.pkg", to: OTHER.addr, dest: "/data", overwrite: false });
  expect(errors).toEqual([]);
});

test("what is there already is replaced only when asked", async ({ page }) => {
  await seedTwo(page);
  const sent = await openFiles(page, { exists: true, replaceable: true });
  await page.getByRole("checkbox", { name: /one\.pkg/ }).click();
  await page.getByTestId("files-selection-bar").getByRole("button", { name: "Copy to another PS4" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "See what will be copied" }).click();
  await expect(dialog.getByText("These are already on Bedroom.", { exact: false })).toBeVisible();
  const go = dialog.getByRole("button", { name: "Copy to Bedroom" });
  await expect(go).toBeDisabled();
  await dialog.getByText("Replace them").click();
  await go.click();
  await expect.poll(() => sent.at(-1)?.body.overwrite).toBe(true);
});

test("no room on the other PS4: it says so and does not start", async ({ page }) => {
  await seedTwo(page);
  await openFiles(page, { free_bytes: 100, fits: false });
  await page.getByRole("checkbox", { name: /one\.pkg/ }).click();
  await page.getByTestId("files-selection-bar").getByRole("button", { name: "Copy to another PS4" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "See what will be copied" }).click();
  await expect(dialog.getByText("Not enough space on Bedroom", { exact: false })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Copy to Bedroom" })).toBeDisabled();
});

test("a failed copy says which PS4 went away, and its unfinished part can be removed", async ({ page }) => {
  await seedTwo(page);
  const posted: { path: string; body: Record<string, unknown> }[] = [];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push({ path, body: bodyOf(req) });
    if (path === "/api/transfers")
      return {
        body: {
          transfers: [
            {
              id: "t1",
              addr: OTHER.addr,
              from_addr: TEST_PS4.addr,
              src: "/data/one.pkg",
              dest: "/data",
              job_id: "00112233445566778899aabbccddeeff",
              state: "failed",
              bytes_done: 1024,
              bytes_total: 4096,
              error: "connection refused",
              reason: "copy_from_gone",
            },
          ],
        },
      };
    if (path === "/api/ps4/unfinished/discard") return { body: { ok: true } };
    return undefined;
  });
  await openScreen(page, "/transfers", "Activity & Logs");
  await expect(page.getByText("From Living room to Bedroom")).toBeVisible();
  await expect(page.getByText("The PS4 you are copying from isn't answering.", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Remove the unfinished part" }).click();
  // It asks first: what was copied is deleted.
  expect(posted.some((p) => p.path === "/api/ps4/unfinished/discard")).toBe(false);
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete" }).click();
  await expect(page.getByText("The unfinished part was removed from the PS4.")).toBeVisible();
  const last = posted.find((p) => p.path === "/api/ps4/unfinished/discard");
  expect(last?.body).toEqual({ addr: OTHER.addr, job_id: "00112233445566778899aabbccddeeff" });
});
