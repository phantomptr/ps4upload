// "Choose…" beside a path box in a browser: the folders of the computer the engine runs on, against
// the made-up engine. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

for (const viewport of [
  { width: 1440, height: 900 },
  { width: 390, height: 844 },
]) {
  test(`a Collection folder is picked from the engine's computer (${viewport.width}px)`, async ({ page }) => {
    const { errors } = watchErrors(page);
    await page.setViewportSize(viewport);
    await seedConsole(page);
    let saved: unknown;
    await mockEngine(page, (path, req) => {
      if (path === "/api/local/roots") return { body: { roots: [{ path: "/home/me", name: "Home", kind: "home" }] } };
      if (path === "/api/local/list") {
        const at = new URL(req.url()).searchParams.get("path");
        return at === "/home/me"
          ? { body: { path: at, parent: "/home", entries: [{ name: "Games", kind: "dir", size: 0, mtime: 0 }, { name: "note.txt", kind: "file", size: 3, mtime: 0 }] } }
          : { body: { path: at, parent: "/home/me", entries: [] } };
      }
      if (path === "/api/collection/settings" && req.method() !== "GET") {
        saved = bodyOf(req).folders;
        return { body: { folders: saved, online_covers: true, trash: true } };
      }
      return undefined;
    });
    await openScreen(page, "/games", "Games");
    await page.getByRole("button", { name: "Add a folder" }).first().click();
    await page.getByTestId("browse-engine").click();
    const dialog = page.getByRole("dialog").last();
    // Only folders are offered for a folder.
    await expect(dialog.getByText("note.txt")).toHaveCount(0);
    await dialog.getByRole("button", { name: "Games" }).click();
    await expect(dialog.getByText("/home/me/Games")).toBeVisible();
    await dialog.getByTestId("browse-use-folder").click();
    await expect.poll(() => saved).toEqual(["/home/me/Games"]);
    expect(errors).toEqual([]);
  });
}
