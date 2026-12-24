// A finished upload shows in the folder on screen by itself. Found with a pretend PS4: the file was
// there, and Files went on saying "This folder is empty".
import { expect, test } from "@playwright/test";
import { mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

for (const others of [0, 3])
  test(`an uploaded file appears in the open folder (${others} files there before)`, async ({ page }) => {
    const { errors } = watchErrors(page);
    await seedConsole(page);
    const film = { name: "film.bin", kind: "file", size: 6e7, mtime: 1765000000 };
    const before = Array.from({ length: others }, (_, i) => ({ name: `old${i}.bin`, kind: "file", size: 9, mtime: 1765000000 }));
    let state = "none";
    await mockEngine(page, (path, req) => {
      if (path === "/api/ps4/fs/list") return { body: { path: "/data/films", entries: state === "done" ? [...before, film] : before, more: false } };
      if (path === "/api/upload/stage") return { body: { upload_id: "s1", files: [{ path: "/tmp/s1/film.bin" }], root: null } };
      if (path === "/api/transfers" && req.method() === "POST") {
        state = "running";
        return { body: { id: "t1" } };
      }
      if (path === "/api/transfers")
        return {
          body: {
            transfers:
              state === "none" ? [] : [{ id: "t1", addr: "192.0.2.10", src: "/tmp/s1/film.bin", dest: "/data/films", state, bytes_done: state === "done" ? 6e7 : 1e7, bytes_total: 6e7, files_done: 0, files_total: 1, speed_bps: 0 }],
          },
        };
      return undefined;
    });
    await page.goto("/#/files?path=%2Fdata%2Ffilms");
    if (others) await expect(page.getByText("old0.bin", { exact: true })).toBeVisible();
    else await expect(page.getByText("This folder is empty.")).toBeVisible();
    const pick = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Add files", exact: true }).click();
    await (await pick).setFiles({ name: "film.bin", mimeType: "application/octet-stream", buffer: Buffer.from("film!!") });
    await expect.poll(() => state).toBe("running");
    const row = page.getByRole("button", { name: /film\.bin/ }).or(page.getByText("film.bin", { exact: true }));
    if (others) await page.getByRole("checkbox", { name: /old1\.bin/ }).check();
    state = "done";
    // Nobody presses Refresh.
    await expect(page.getByRole("main").locator('[data-testid^="files-row"], li, tr').filter({ hasText: "film.bin" }).or(row).first()).toBeVisible();
    await expect(page.getByText("This folder is empty.")).toHaveCount(0);
    // What was ticked stays ticked.
    if (others) await expect(page.getByRole("checkbox", { name: /old1\.bin/ })).toBeChecked();
    expect(errors).toEqual([]);
  });
