// Files in a real browser, against the made-up engine (fixtures/engine.ts): moving between folders,
// an empty folder, a new folder, a rename, deleting one item and several after asking, and a folder
// that could not be read. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import {
  FAILED_500,
  INTERNAL,
  INTERNAL_TEXT,
  bodyOf,
  mockEngine,
  openScreen,
  seedConsole,
  stagedNames,
  watchErrors,
  type Answer,
} from "./fixtures/engine";

const dir = (name: string) => ({ name, kind: "dir", size: 0, mtime: 1765000000 });
const file = (name: string, size = 2048) => ({ name, kind: "file", size, mtime: 1765000000 });

/** A small made-up file system: /data with pkg/ (two packages) and a note. */
const TREE: Record<string, unknown[]> = {
  "/data": [dir("pkg"), file("note.txt", 5)],
  "/data/pkg": [file("one.pkg", 4096), file("two.pkg", 8192)],
  "/data/empty": [],
};

function listing(req: import("@playwright/test").Request): Answer {
  const path = new URL(req.url()).searchParams.get("path") ?? "/";
  return { body: { path, entries: TREE[path] ?? [], more: false } };
}

const files = (page: Page) => page.getByRole("region", { name: "Files in this folder" });

test("Files asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/files", "Files");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a folder opens, the path shows where you are, and Up goes back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) => (path === "/api/ps4/fs/list" ? listing(req) : undefined));
  await page.goto("/#/files?path=%2Fdata");
  await expect(files(page).getByText("Items: 2")).toBeVisible();
  await expect(files(page).getByText("note.txt")).toBeVisible();
  await files(page).getByRole("button", { name: "pkg", exact: true }).click();
  await expect(files(page).getByText("one.pkg")).toBeVisible();
  const where = page.getByRole("navigation", { name: "Location" });
  await expect(where.getByRole("button", { name: "pkg" })).toHaveAttribute("aria-current", "location");
  await page.getByRole("button", { name: "Up one level" }).click();
  await expect(files(page).getByText("note.txt")).toBeVisible();
  await expect(page.getByRole("button", { name: "Root folder (/)" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("an empty folder says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) => (path === "/api/ps4/fs/list" ? listing(req) : undefined));
  await page.goto("/#/files?path=%2Fdata%2Fempty");
  await expect(files(page).getByText("This folder is empty.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("New folder makes it in the folder that is open", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let made: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/ps4/fs/mkdir") {
      made = bodyOf(req);
      return { body: { ok: true } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await expect(files(page).getByText("note.txt")).toBeVisible();
  await page.getByRole("button", { name: "New folder" }).click();
  const dialog = page.getByRole("dialog", { name: "New folder" });
  await dialog.getByRole("textbox", { name: "Name" }).fill("games");
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog).toHaveCount(0);
  expect(made).toMatchObject({ addr: "192.0.2.10", path: "/data/games" });
  expect(errors).toEqual([]);
});

test("a file is renamed from its menu", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let renamed: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/ps4/fs/rename") {
      renamed = bodyOf(req);
      return { body: { ok: true } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByRole("button", { name: "More for note.txt" }).click();
  await page.getByRole("menuitem", { name: "Rename", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Rename note.txt" });
  await expect(dialog.getByRole("textbox", { name: "Name" })).toHaveValue("note.txt");
  await dialog.getByRole("textbox", { name: "Name" }).fill("notes.txt");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog).toHaveCount(0);
  expect(renamed).toMatchObject({ from: "/data/note.txt", to: "/data/notes.txt" });
  expect(errors).toEqual([]);
});

test("a file is deleted after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const deleted: string[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    // The PS4 keeps a finished job on its list for a while.
    if (path === "/api/ps4/jobs") return { body: { jobs: deleted.map((_, i) => ({ id: `del${i + 1}`, kind: "delete", state: "done", done: 1, total: 1 })) } };
    if (path === "/api/ps4/fs/delete") {
      deleted.push(String(bodyOf(req).path));
      return { body: { job: `del${deleted.length}` } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByRole("button", { name: "More for note.txt" }).click();
  await page.getByRole("menuitem", { name: "Delete", exact: true }).click();
  const ask = page.getByRole("alertdialog", { name: "Delete note.txt" });
  await expect(ask.getByText("Delete this file from the PS4? This can't be undone.")).toBeVisible();
  await ask.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Deleted note.txt.")).toBeVisible();
  expect(deleted).toEqual(["/data/note.txt"]);
  expect(errors).toEqual([]);
});

test("several picked files are deleted one after another, after one question", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const deleted: string[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    // The PS4 keeps a finished job on its list for a while.
    if (path === "/api/ps4/jobs") return { body: { jobs: deleted.map((_, i) => ({ id: `del${i + 1}`, kind: "delete", state: "done", done: 1, total: 1 })) } };
    if (path === "/api/ps4/fs/delete") {
      deleted.push(String(bodyOf(req).path));
      return { body: { job: `del${deleted.length}` } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata%2Fpkg");
  await page.getByRole("checkbox", { name: "Select all" }).check();
  const bar = page.getByTestId("files-selection-bar");
  await expect(bar.getByText("2 selected")).toBeVisible();
  await bar.getByRole("button", { name: "Delete", exact: true }).click();
  const ask = page.getByRole("alertdialog", { name: "Delete 2 items?" });
  await ask.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Deleted 2.")).toBeVisible();
  expect(deleted).toEqual(["/data/pkg/one.pkg", "/data/pkg/two.pkg"]);
  expect(errors).toEqual([]);
});

test("leaving Files ends a delete of several items: the rest are never deleted later", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const deleted: string[] = [];
  let running = true;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/ps4/jobs" && running) return { body: { jobs: [{ id: "del1", kind: "delete", state: "running", done: 1, total: 9 }] } };
    if (path === "/api/ps4/fs/delete") {
      deleted.push(String(bodyOf(req).path));
      return { body: { job: `del${deleted.length}` } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata%2Fpkg");
  await page.getByRole("checkbox", { name: "Select all" }).check();
  await page.getByTestId("files-selection-bar").getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("alertdialog", { name: "Delete 2 items?" }).getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Deleting one.pkg")).toBeVisible();
  // To another screen while the first one is being deleted.
  await page.evaluate(() => (window.location.hash = "#/volumes"));
  await expect(page.getByRole("heading", { level: 1, name: "Volumes" })).toBeVisible();
  const said = /deleting stopped after one\.pkg: 1 of 2 deleted/;
  await expect(page.getByText(said).filter({ visible: true })).toBeVisible();
  running = false;
  // Back again: the first one is seen to its end, the second is left alone.
  await page.evaluate(() => (window.location.hash = "#/files"));
  await expect(files(page)).toBeVisible();
  await expect(page.getByText("Deleting one.pkg")).toHaveCount(0);
  await page.waitForTimeout(1500);
  expect(deleted).toEqual(["/data/pkg/one.pkg"]);
  await expect(page.getByRole("main").getByText(said).filter({ visible: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a link to a folder opens it in a Files screen already open, once", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) => (path === "/api/ps4/fs/list" ? listing(req) : undefined));
  const go = (hash: string) => page.evaluate((h) => (window.location.hash = h), hash);
  await page.goto("/#/files?path=%2Fdata");
  await expect(files(page).getByText("note.txt")).toBeVisible();
  await go("#/volumes");
  await expect(page.getByRole("heading", { level: 1, name: "Volumes" })).toBeVisible();
  await go("#/files?path=%2Fdata%2Fpkg");
  await expect(files(page).getByText("one.pkg")).toBeVisible();
  // Left in another folder: coming back shows that one.
  await page.getByRole("button", { name: "Up one level" }).click();
  await expect(files(page).getByText("note.txt")).toBeVisible();
  await go("#/volumes");
  await expect(page.getByRole("heading", { level: 1, name: "Volumes" })).toBeVisible();
  await go("#/files");
  await expect(files(page).getByText("note.txt")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a folder that could not be read is shown in plain words and retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path, req) => (path === "/api/ps4/fs/list" ? (fail ? INTERNAL : listing(req)) : undefined));
  await page.goto("/#/files?path=%2Fdata");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await files(page).getByRole("button", { name: "Retry" }).click();
  await expect(files(page).getByText("note.txt")).toBeVisible();
  expect(errors).toEqual([]);
});

/** Two USB drives, one with a name. */
const DRIVES = {
  ok: true,
  volumes: [
    { path: "/user", fs: "ufs", total: 862e9, free: 412e9, writable: true },
    { path: "/mnt/usb0", fs: "exfatfs", device: "/dev/da0s1", total: 2e12, free: 1e12, writable: true, drive_id: "s:1", drive_name: "Backup HDD" },
    { path: "/mnt/usb1", fs: "exfatfs", device: "/dev/da1s1", total: 1e12, free: 5e11, writable: true, drive_id: "s:2" },
  ],
};

test("a named drive shows its name in Files and when something on it is deleted", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/fs/list") return { body: { path: "/mnt/usb0", entries: [file("save.zip")], more: false } };
    if (path === "/api/ps4/volumes") return { body: DRIVES };
    return undefined;
  });
  await page.goto("/#/files?path=%2Fmnt%2Fusb0");
  await expect(page.getByTestId("files-drives").getByRole("button", { name: /Backup HDD/ })).toBeVisible();
  await expect(page.getByRole("navigation", { name: "Location" }).getByText("Backup HDD")).toBeVisible();
  await page.getByRole("button", { name: "More for save.zip" }).click();
  await page.getByRole("menuitem", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("alertdialog", { name: "Delete save.zip" }).getByText("On Backup HDD (/mnt/usb0).")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a drive is named on Volumes; without the engine's help it is not offered", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let named: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/drive-name") {
      named = bodyOf(req);
      return { body: { name: "Games SSD" } };
    }
    if (path === "/api/ps4/volumes") return { body: DRIVES };
    return undefined;
  });
  await openScreen(page, "/volumes", "Volumes");
  await expect(page.getByRole("button", { name: /^Name this drive/ })).toHaveCount(2);
  await page.getByRole("button", { name: "Name this drive: USB drive 2" }).click();
  const dialog = page.getByRole("dialog", { name: "Name this drive" });
  await dialog.getByRole("textbox", { name: "Name" }).fill("Games SSD");
  await dialog.getByRole("button", { name: "Save name" }).click();
  await expect(dialog).toHaveCount(0);
  expect(named).toEqual({ addr: "192.0.2.10", drive_id: "s:2", name: "Games SSD" });
  expect(errors).toEqual([]);
});

test("double-clicking a payload asks, then sends it to the loader; the helper is refused", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const elf = Buffer.concat([Buffer.from([0x7f, 0x45, 0x4c, 0x46]), Buffer.from("payload")]);
  const sent: { url: string; size: number }[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list")
      return { body: { path: "/data", entries: [file("ftp.elf", elf.length), file("ps4upload.elf", 99)], more: false } };
    if (path === "/api/payload/send") {
      sent.push({ url: new URL(req.url()).search, size: req.postDataBuffer()?.length ?? 0 });
      return { body: { ok: true, bytes: elf.length } };
    }
    return undefined;
  });
  await page.route("**/api/ps4/fs/download?**", (route) => route.fulfill({ contentType: "application/octet-stream", body: elf }));
  await page.goto("/#/files?path=%2Fdata");
  await files(page).getByText("ftp.elf").dblclick();
  const ask = page.getByRole("alertdialog", { name: "Run ftp.elf on the PS4?" });
  await ask.getByRole("button", { name: "Cancel" }).click();
  expect(sent).toEqual([]);
  await files(page).getByText("ftp.elf").dblclick();
  await ask.getByRole("button", { name: "Run payload" }).click();
  await expect(page.getByText("to port 9021. Wait for the payload to start", { exact: false })).toBeVisible();
  expect(sent).toEqual([{ url: "?host=192.0.2.10&port=9021", size: elf.length }]);
  await files(page).getByText("ps4upload.elf").dblclick();
  await expect(page.getByText("This is a PS4Upload helper.", { exact: false })).toBeVisible();
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  expect(sent).toHaveLength(1);
  expect(errors).toEqual([]);
});

test("This computer lists its drives, and what changed last on top when asked; the choice is kept", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/local/roots")
      return { body: { roots: [{ path: "C:\\Users\\me", name: "me", kind: "home" }, { path: "D:\\", name: "D:", kind: "drive" }] } };
    if (path === "/api/local/list") {
      const at = new URL(req.url()).searchParams.get("path");
      return {
        body: {
          path: at,
          parent: null,
          entries: at === "D:\\" ? [{ name: "a-old.pkg", kind: "file", size: 1, mtime: 10 }, { name: "z-new.pkg", kind: "file", size: 1, mtime: 99 }] : [],
        },
      };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByTestId("files-two-pane").click();
  const pane = page.getByTestId("local-pane");
  await pane.getByRole("button", { name: "D:" }).click();
  await expect(pane.getByRole("listitem")).toHaveText([/a-old/, /z-new/]);
  await pane.getByRole("button", { name: "A to Z" }).click();
  await expect(pane.getByRole("listitem")).toHaveText([/z-new/, /a-old/]);
  await page.reload();
  await expect(page.getByTestId("local-pane").getByRole("button", { name: "Newest first" })).toBeVisible();
  await expect(page.getByTestId("local-pane").getByRole("listitem")).toHaveText([/z-new/, /a-old/]);
  expect(errors).toEqual([]);
});

test("Refresh while a folder is still being read shows the newer answer, not the older one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  let asked = 0;
  let late: (() => void) | undefined;
  const lateSent = new Promise<void>((done) => (late = done));
  await page.route(
    (url) => url.pathname === "/api/ps4/fs/list",
    async (route) => {
      const json = (entries: unknown[]) =>
        route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ path: "/data", entries, more: false }) });
      if (asked++ === 0) {
        // The first read: what the folder held before, answered only after the second.
        await new Promise((r) => setTimeout(r, 1200));
        await json([file("before.txt")]);
        late?.();
        return;
      }
      return json([file("after.txt")]);
    },
  );
  await page.goto("/#/files?path=%2Fdata");
  await page.getByRole("button", { name: "Refresh", exact: true }).click();
  await expect(files(page).getByText("after.txt")).toBeVisible();
  await lateSent;
  await page.waitForTimeout(300);
  await expect(files(page).getByText("before.txt")).toHaveCount(0);
  await expect(files(page).getByText("after.txt")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a snapshot of a folder is made, put back after asking, and deleted after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const sent: { path: string; body: Record<string, unknown> }[] = [];
  let kept: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/ps4/backup/list") return { body: { snapshots: kept } };
    if (path === "/api/ps4/backup/snapshot") {
      sent.push({ path, body: bodyOf(req) });
      kept = [{ tag: "pkg-keep", timestamp: 1765000000, files: 2, bytes: 12288, partial: true }];
      return { body: { ok: true, files: 2, bytes: 12288, skipped: 0, failed: 1 } };
    }
    if (path === "/api/ps4/backup/restore") {
      sent.push({ path, body: bodyOf(req) });
      return { body: { ok: true, files: 2, bytes: 12288, skipped: 0, failed: 0 } };
    }
    if (path === "/api/ps4/backup/delete") {
      sent.push({ path, body: bodyOf(req) });
      kept = [];
      return { body: { ok: true } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata%2Fpkg");
  await expect(files(page).getByText("one.pkg")).toBeVisible();
  await page.getByRole("toolbar", { name: "File actions" }).getByRole("button", { name: "More actions" }).click();
  await page.getByRole("menuitem", { name: "Make a snapshot of this folder" }).click();
  await expect(page.getByRole("heading", { name: "Console snapshots" })).toBeVisible();
  await expect(page.getByLabel("What to copy")).toHaveValue("/data/pkg");
  await page.getByLabel("Name for this snapshot").fill("pkg-keep");
  await page.getByRole("button", { name: "Create snapshot" }).click();
  // What could not be copied is said.
  await expect(page.getByText(/Copied 2 files into the snapshot .* 1 files could not be copied\./)).toBeVisible();
  const row = page.getByTestId("snapshot-row");
  await expect(row).toContainText("pkg-keep");
  await expect(row.getByText("Incomplete")).toBeVisible();
  expect(sent).toEqual([
    { path: "/api/ps4/backup/snapshot", body: { addr: "192.0.2.10", tag: "pkg-keep", path: "/data/pkg" } },
  ]);

  // Putting it back asks first; Cancel changes nothing.
  await row.getByRole("button", { name: "Restore: pkg-keep" }).click();
  const ask = page.getByRole("alertdialog", { name: "Restore this snapshot?" });
  await ask.getByRole("button", { name: "Cancel" }).click();
  expect(sent).toHaveLength(1);
  await row.getByRole("button", { name: "Restore: pkg-keep" }).click();
  await ask.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(page.getByText("Restored 2 files")).toBeVisible();

  await row.getByRole("button", { name: "Delete: pkg-keep" }).click();
  await page.getByRole("alertdialog", { name: "Delete this snapshot?" }).getByRole("button", { name: "Delete" }).click();
  await expect(page.getByText("No snapshots yet")).toBeVisible();
  expect(sent.slice(1)).toEqual([
    { path: "/api/ps4/backup/restore", body: { addr: "192.0.2.10", tag: "pkg-keep", timestamp: 1765000000 } },
    { path: "/api/ps4/backup/delete", body: { addr: "192.0.2.10", tag: "pkg-keep", timestamp: 1765000000 } },
  ]);
  await page.getByRole("button", { name: "Back to files" }).click();
  await expect(files(page).getByText("one.pkg")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a text file is previewed, and a typed path opens its folder", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/ps4/fs/download") return { body: "hello from the PS4" };
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByRole("button", { name: "More for note.txt" }).click();
  await page.getByRole("menuitem", { name: "Preview" }).click();
  const dialog = page.getByRole("dialog", { name: "note.txt" });
  await expect(dialog.getByText("hello from the PS4")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);

  await page.getByTestId("files-go-to").click();
  await page.getByRole("combobox", { name: "Go to path" }).fill("/data/pkg");
  await page.keyboard.press("Enter");
  await expect(files(page).getByText("one.pkg")).toBeVisible();
  expect(errors).toEqual([]);
});

test("one of the PS4's own files downloads after one question, and is not asked about again", async ({ page }) => {
  await seedConsole(page);
  const asked: (string | null)[] = [];
  await mockEngine(page, (path) =>
    path === "/api/ps4/fs/list" ? { body: { entries: [{ name: "app.db", kind: "file", size: 10, mtime: 0 }, { name: "b.db", kind: "file", size: 10, mtime: 0 }], truncated: false } } : undefined,
  );
  page.on("download", (d) => void asked.push(new URL(d.url()).searchParams.get("unsafe_read")));
  await openScreen(page, "/files?path=/system_data/priv/mms", "Files");
  const save = async (name: string) => {
    await page.getByRole("button", { name: `More for ${name}` }).click();
    await page.getByRole("menuitem", { name: "Download", exact: true }).click();
  };
  await save("app.db");
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("Download one of the PS4's own files?");
  await ask.getByRole("button", { name: "Cancel" }).click();
  expect(asked).toEqual([]);
  await save("app.db");
  await ask.getByRole("button", { name: "Download a copy" }).click();
  await expect.poll(() => asked).toEqual(["1"]);
  await save("b.db");
  await expect.poll(() => asked).toEqual(["1", "1"]);
  await expect(ask).toHaveCount(0);
});

test("a typed path may miss its slash, what is no path is said, and Recent keeps where you went", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/fs/list" ? { body: { entries: [{ name: "deep", kind: "dir", size: 0, mtime: 0 }], truncated: false } } : undefined));
  await openScreen(page, "/files?path=/data", "Files");
  const type = async (text: string) => {
    await page.getByTestId("files-go-to").click();
    const box = page.getByRole("combobox", { name: "Go to path" });
    await box.fill(text);
    await box.press("Enter");
  };
  await type("C:\\games");
  await expect(page.getByText("That isn't a folder on the PS4. Type it like /data/pkg.")).toBeVisible();
  await type("user/home");
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem("ps4upload.files.recent.192.0.2.10") ?? "[]") as string[])).toContain("/user/home");
  // Two folders further in: one place on the list, not three.
  const deep = files(page).getByRole("button", { name: "deep", exact: true });
  const where = page.getByRole("navigation", { name: "Location" });
  await deep.click();
  await expect(where.getByRole("button", { name: "deep" })).toHaveCount(1);
  await deep.click();
  await expect(where.getByRole("button", { name: "deep" })).toHaveCount(2);
  await expect.poll(() => page.evaluate(() => (JSON.parse(localStorage.getItem("ps4upload.files.recent.192.0.2.10") ?? "[]") as string[]).filter((p) => p.startsWith("/user")))).toEqual(["/user/home/deep/deep"]);
});

test("files and folders are added from the toolbar, and the list comes right after the path", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const staged: string[] = [];
  const sent: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/upload/stage") {
      const rel = new URL(req.url()).searchParams.get("relpath");
      if (stagedNames(req).length === 0) return { body: { upload_id: "u1", files: [], root: null } };
      staged.push(rel ?? "file");
      return { body: { upload_id: "u1", files: [{ path: `/srv/u1/${rel ?? "new.pkg"}` }], root: rel ? `/srv/u1/${rel.split("/")[0]}` : null } };
    }
    if (path === "/api/transfers" && req.method() === "POST") {
      sent.push(bodyOf(req).src);
      return { body: { id: `t${sent.length}` } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await expect(files(page).getByText("note.txt")).toBeVisible();
  const bar = page.getByRole("toolbar", { name: "File actions" });
  // One main button, with its words.
  const primary = await page.getByRole("main").locator("a, button").evaluateAll((els) => els.filter((e) => e.className.includes("var(--accent-fill)")).map((e) => e.textContent?.trim()));
  expect(primary).toEqual(["Add files"]);
  const chooser = page.waitForEvent("filechooser");
  await bar.getByRole("button", { name: "Add files" }).click();
  await (await chooser).setFiles({ name: "new.pkg", mimeType: "application/octet-stream", buffer: Buffer.from("x") });
  await expect.poll(() => sent).toEqual(["/srv/u1/new.pkg"]);

  // Nothing between the path and the list.
  await page.getByRole("status").getByRole("button", { name: "Dismiss" }).click();
  const path = (await page.getByRole("navigation", { name: "Location" }).locator("..").boundingBox())!;
  const list = (await files(page).boundingBox())!;
  expect(list.y - (path.y + path.height)).toBeLessThan(24);

  // Dropped on the list: a file, and a folder with its files' places.
  const drop = await page.evaluateHandle(() => {
    const dt = new DataTransfer();
    dt.items.add(new File(["x"], "dropped.pkg"));
    return dt;
  });
  await files(page).dispatchEvent("dragover", { dataTransfer: drop });
  await expect(page.getByText("Drop to upload", { exact: false })).toBeVisible();
  await files(page).dispatchEvent("drop", { dataTransfer: drop });
  await expect.poll(() => sent.length).toBe(2);
  expect(staged).toEqual(["file", "file"]);
  await expect(page.getByText("Drop to upload", { exact: false })).toHaveCount(0);

  // A path on the engine's computer is one of the other ways.
  await bar.getByRole("button", { name: "Other ways to add" }).click();
  await page.getByTestId("files-add-by-path").click();
  const dialog = page.getByRole("dialog", { name: "Upload from a path" });
  await dialog.getByRole("textbox").fill("/srv/big.pkg");
  await dialog.getByRole("button", { name: "Upload here" }).click();
  await expect.poll(() => sent.at(-1)).toBe("/srv/big.pkg");
  await expect(dialog).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the toolbar's search looks in the open folder", async ({ page }) => {
  await seedConsole(page);
  const started: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return listing(req);
    if (path === "/api/ps4/search" && req.method() === "POST") started.push(bodyOf(req));
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata%2Fpkg");
  const field = page.getByRole("searchbox", { name: "Search this folder" });
  await field.fill("*.pkg");
  await field.press("Enter");
  await expect(page.getByText("Game One.pkg", { exact: true })).toBeVisible();
  await expect(page.getByLabel("Name", { exact: true })).toHaveValue("*.pkg");
  expect(started).toEqual([expect.objectContaining({ path: "/data/pkg", pattern: "*.pkg" })]);
  // Pressed with nothing typed it only opens the search.
  await page.getByRole("button", { name: "Back to files" }).click();
  await field.fill("");
  await page.getByTestId("files-search").click();
  await expect(page.getByRole("button", { name: "Back to files" })).toBeVisible();
  expect(started).toHaveLength(1);
});

test("on a phone the first file is on screen without scrolling", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await seedConsole(page);
  await page.addInitScript(() => window.localStorage.setItem("ps4upload.files.folders.v1", JSON.stringify(["/data/pkg", "/data/homebrew"])));
  await mockEngine(page, (path, req) => (path === "/api/ps4/fs/list" ? listing(req) : undefined));
  await page.goto("/#/files?path=%2Fdata%2Fpkg");
  const first = files(page).getByText("one.pkg");
  await expect(first).toBeVisible();
  const nav = (await page.locator("[data-bottom-nav]").boundingBox())!;
  const box = (await first.boundingBox())!;
  expect(box.y + box.height).toBeLessThan(nav.y);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

test("sizes of the folder before, answered late, never show in the folder on show", async ({ page }) => {
  await seedConsole(page);
  const dir = (name: string) => ({ name, kind: "dir", size: 0, mtime: 1765000000 });
  await mockEngine(page, (path, req) => {
    if (path !== "/api/ps4/fs/list") return undefined;
    const at = new URL(req.url()).searchParams.get("path") ?? "";
    return { body: { path: at, entries: at === "/data" ? [dir("a"), dir("b")] : [dir("CUSA00001")], more: false } };
  });
  let late: (() => Promise<void>) | undefined;
  await page.route("**/api/ps4/folder-sizes?**", async (route) => {
    const at = new URL(route.request().url()).searchParams.get("dir") ?? "";
    const size = at === "/data/a" ? 111 * 1024 ** 3 : 2 * 1024 ** 3;
    const answer = () =>
      route.fulfill({ json: { root: null, children: { CUSA00001: { bytes: size, files: 1, dirs: 1, errors: 0, updated_at: 1765000000, stale: false } }, queue: { running: null, queued: [], keep_fresh: false } } });
    if (at === "/data/a" && !late) late = answer;
    else await answer();
  });
  await page.goto("/#/files?path=%2Fdata%2Fa");
  await expect(page.getByText("CUSA00001").first()).toBeVisible();
  await expect.poll(() => !!late).toBe(true);
  await page.evaluate(() => (location.hash = "#/files?path=%2Fdata%2Fb"));
  await expect(page.getByText("2.00 GiB").locator("visible=true").first()).toBeVisible();
  await late?.();
  await page.waitForTimeout(300);
  await expect(page.getByText(/^111/).locator("visible=true")).toHaveCount(0);
  await expect(page.getByText("2.00 GiB").locator("visible=true").first()).toBeVisible();
});
