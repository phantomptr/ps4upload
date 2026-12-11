// Mesh Drive on Shared Folders, against a made-up engine: no engine runs, no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const DRIVE = {
  id: "aa11",
  name: "Saves",
  hub: "/data/mesh/saves",
  created: 1765000000000,
  by: "me",
  members: [
    { id: "m1", device: "me", device_name: "Mac", path: "/Users/me/Saves", approved: true, paused: false, joined: 1765000000000 },
    { id: "m2", device: "them", device_name: "Office PC", path: "D:\\Saves", approved: true, paused: false, joined: 1765000000000 },
  ],
};

const status = (over: object) => ({
  state: "idle", detail: "", last_ok: 1765000000000, files: 60, uploaded: 0, downloaded: 0, deleted: 0, conflicts: 0, held_deletes: 0, held_paths: [], ...over,
});

const list = (s: object) => ({
  supported: true, me: "me", kind: "desktop", suggest: null, free: { aa11: 5e9 }, elsewhere: [],
  drives: [DRIVE],
  local: [{ drive: "aa11", member: "m1", path: "/Users/me/Saves", status: s }],
});

test("deletes a drive holds back go ahead only once the person says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) => {
    if (path === "/api/sources") return { body: { sources: [] } };
    if (path === "/api/drive") return { body: list(status({ state: "confirm", held_deletes: 52, held_paths: ["a.sav", "b.sav"] })) };
    if (path === "/api/drive/confirm") return { body: { supported: true, ok: true } };
    return undefined;
  });
  await openScreen(page, "/shared-folders", "Shared Folders");
  await expect(page.getByRole("heading", { name: "Saves", exact: true })).toBeVisible();
  await expect(page.getByText("52 files would be deleted everywhere. Nothing was deleted yet.")).toBeVisible();

  const confirms = () => asked.filter((a) => a.includes("/api/drive/confirm")).length;
  await page.getByRole("button", { name: "Review the deletes" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog.getByText("a.sav", { exact: true })).toBeVisible();
  await expect(dialog.getByText("…and 50 more")).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  expect(confirms()).toBe(0);

  await page.getByRole("button", { name: "Review the deletes" }).click();
  await dialog.getByRole("button", { name: "Delete everywhere" }).click();
  await expect.poll(confirms).toBe(1);
  expect(errors).toEqual([]);
});

test("a new drive: its home and this device's folder are picked and checked before it is made", async ({ page }) => {
  await seedConsole(page);
  const asked = await mockEngine(page, (path, req) => {
    const ok = (p: string) => ({ path: p, ok: true, exists: true, will_create: false, files: 0, more: false, marker: false, problem: null, detail: null });
    if (path === "/api/sources") return { body: { sources: [] } };
    if (path === "/api/drive") return { body: { ...list(status({})), drives: [], local: [] } };
    if (path === "/api/drive/check") {
      const b = JSON.parse(req.postData() ?? "{}") as { hub?: string; hub_name?: string; path?: string };
      return { body: { supported: true, hub: b.hub ? ok(`${b.hub}/${b.hub_name}`) : null, local: b.path ? ok(b.path) : null } };
    }
    if (path === "/api/drive/create") return { body: { supported: true, ok: true, drive: "aa11" } };
    if (path === "/api/ps4/fs/list") return { body: { path: "/data", entries: [{ name: "homebrew", kind: "dir", size: 0, mtime: 0 }], more: false } };
    if (path === "/api/local/roots") return { body: { roots: [{ path: "/Users/me", name: "me", kind: "home" }] } };
    if (path === "/api/local/list") return { body: { path: "/Users/me", parent: "/Users", entries: [] } };
    return undefined;
  });
  await openScreen(page, "/shared-folders", "Shared Folders");
  await page.getByRole("button", { name: "New Mesh Drive" }).first().click();
  const dialog = page.getByRole("dialog", { name: "New Mesh Drive" });
  await dialog.getByLabel("1. Name the drive").fill("Shared");
  const create = dialog.getByRole("button", { name: "Create", exact: true });
  await expect(create).toBeDisabled();

  await dialog.getByRole("button", { name: "Choose…" }).first().click();
  await page.getByTestId("ps4-folder-dialog").getByRole("button", { name: "homebrew" }).click();
  await page.getByTestId("ps4-use-folder").click();
  await expect(create).toBeDisabled();

  await dialog.getByRole("button", { name: "Choose…" }).first().click();
  await page.getByTestId("browse-use-folder").click();
  await expect(create).toBeEnabled();
  await create.click();
  await expect.poll(() => asked.some((a) => a.includes("/api/drive/create"))).toBe(true);
  await expect(dialog).toBeHidden();
});
