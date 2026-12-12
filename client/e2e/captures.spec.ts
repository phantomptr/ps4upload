// Screenshots & clips in a real browser, against the made-up engine (fixtures/engine.ts): the
// captures on the PS4 and its USB drives are listed, filtered, opened and deleted after asking.
// No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import {
  FAILED_500,
  INTERNAL,
  INTERNAL_TEXT,
  bodyOf,
  mockEngine,
  openScreen,
  seedConsole,
  watchErrors,
  type Answer,
} from "./fixtures/engine";

const TITLE = "Screenshots & Clips";

const CAPTURES: Answer = {
  body: {
    items: [
      { path: "/user/av_contents/photo/Game One/one.jpg", name: "one.jpg", kind: "photo", game: "Game One", size: 2048, mtime: 1767225600, location: "internal", deletable: true },
      { path: "/mnt/usb0/PS4/SHARE/Screenshots/Game Two/two.jpg", name: "two.jpg", kind: "photo", game: "Game Two", size: 4096, mtime: 1767312000, location: "usb", deletable: true },
      { path: "/user/av_contents/video/Game One/clip.mp4", name: "clip.mp4", kind: "video", game: "Game One", size: 1048576, mtime: 1767225600, location: "internal", deletable: true },
    ],
    truncated: false,
  },
};

const list = (page: import("@playwright/test").Page) => page.getByRole("region", { name: "Captures" });

test("Screenshots & clips asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/captures", TITLE);
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("screenshots show first, and the clips are one press away", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) => (path === "/api/ps4/captures" ? CAPTURES : undefined));
  await openScreen(page, "/captures", TITLE);
  const kinds = page.getByRole("tablist", { name: "Captures" });
  await expect(kinds.getByRole("tab", { name: "Screenshots" })).toHaveAttribute("aria-selected", "true");
  await expect(list(page).getByRole("button", { name: "Open one.jpg" })).toBeVisible();
  await expect(list(page).getByRole("button", { name: "Open two.jpg" })).toBeVisible();
  await expect(list(page).getByRole("button", { name: "Open clip.mp4" })).toHaveCount(0);
  await kinds.getByRole("tab", { name: "Video clips" }).click();
  await expect(list(page).getByRole("button", { name: "Open clip.mp4" })).toBeVisible();
  await expect(list(page).getByRole("button", { name: "Open one.jpg" })).toHaveCount(0);
  // The tab is in the address: a link opens it.
  await expect(page).toHaveURL(/tab=videos/);
  expect(asked).toContain("/api/ps4/captures");
  expect(errors).toEqual([]);
});

test("the game filter narrows the list to one game", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/captures" ? CAPTURES : undefined));
  await openScreen(page, "/captures", TITLE);
  await expect(list(page).getByRole("button", { name: "Open two.jpg" })).toBeVisible();
  await page.getByRole("combobox", { name: /^Game/ }).selectOption("Game One");
  await expect(list(page).getByRole("button", { name: "Open one.jpg" })).toBeVisible();
  await expect(list(page).getByRole("button", { name: "Open two.jpg" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("captures on the PS4 itself and on a USB drive are deleted after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const deleted: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/captures") return CAPTURES;
    if (path === "/api/ps4/captures/delete") {
      const b = bodyOf(req);
      deleted.push(b);
      const paths = (b.paths as string[]) ?? [];
      return { body: { results: paths.map((p) => ({ path: p, ok: true })) } };
    }
    return undefined;
  });
  await openScreen(page, "/captures", TITLE);
  // The old note about the PS4's own gallery is gone.
  await expect(page.getByText("use the PS4's Capture Gallery", { exact: false })).toHaveCount(0);
  await page.getByRole("button", { name: "Select one.jpg" }).click();
  await page.getByRole("button", { name: "Select two.jpg" }).click();
  await expect(page.getByRole("button", { name: "Download (2)" })).toBeEnabled();
  await page.getByRole("button", { name: "Delete (2)" }).click();
  const dialog = page.getByRole("dialog", { name: "Delete 2 captures?" });
  await expect(dialog.getByText("can't be brought back", { exact: false })).toBeVisible();
  await expect(dialog.getByText("Not tried on a PS4 yet: if a deleted shot still shows in the PS4's Capture Gallery, restart the PS4.")).toBeVisible();
  await dialog.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Deleted 2", { exact: true })).toBeVisible();
  expect(deleted).toEqual([
    { addr: "192.0.2.10", paths: ["/mnt/usb0/PS4/SHARE/Screenshots/Game Two/two.jpg"] },
    { addr: "192.0.2.10", paths: ["/user/av_contents/photo/Game One/one.jpg"] },
  ]);
  expect(errors).toEqual([]);
});

test("a capture the PS4 refuses to delete is named and stays selected", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/captures") return CAPTURES;
    if (path === "/api/ps4/captures/delete") {
      const paths = (bodyOf(req).paths as string[]) ?? [];
      return {
        body: {
          results: paths.map((p) => (p.endsWith("one.jpg") ? { path: p, ok: false, error: "fs_delete_path_not_allowed" } : { path: p, ok: true })),
        },
      };
    }
    return undefined;
  });
  await openScreen(page, "/captures", TITLE);
  await page.getByRole("button", { name: "Select one.jpg" }).click();
  await page.getByRole("button", { name: "Select two.jpg" }).click();
  await page.getByRole("button", { name: "Delete (2)" }).click();
  await page.getByRole("dialog", { name: "Delete 2 captures?" }).getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Couldn't delete one.jpg.", { exact: false }).first()).toBeVisible();
  await expect(page.getByRole("button", { name: "Select one.jpg" })).toHaveAttribute("aria-pressed", "true");
  expect(errors).toEqual([]);
});

test("the viewer steps through the captures and closes", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/captures" ? CAPTURES : undefined));
  await openScreen(page, "/captures", TITLE);
  // Newest first: two.jpg, then one.jpg.
  await list(page).getByRole("button", { name: "Open two.jpg" }).click();
  const viewer = page.getByTestId("capture-viewer");
  await expect(viewer.getByText("1 of 2")).toBeVisible();
  await viewer.getByRole("button", { name: "Next" }).click();
  await expect(viewer.getByText("2 of 2")).toBeVisible();
  await expect(page.getByRole("dialog", { name: "one.jpg" })).toBeVisible();
  await page.keyboard.press("ArrowLeft");
  await expect(page.getByRole("dialog", { name: "two.jpg" })).toBeVisible();
  await viewer.getByRole("button", { name: "Close" }).click();
  await expect(page.getByTestId("capture-viewer")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("no captures: each kind says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/captures" ? { body: { items: [], truncated: false } } : undefined));
  await openScreen(page, "/captures", TITLE);
  await expect(page.getByText("No screenshots found on this PS4 or its USB drives.")).toBeVisible();
  await page.getByRole("tab", { name: "Video clips" }).click();
  await expect(page.getByText("No video clips found on this PS4 or its USB drives.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a failed list is shown in plain words, and Retry asks again", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/captures" ? (fail ? INTERNAL : CAPTURES) : undefined));
  await openScreen(page, "/captures", TITLE);
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(list(page).getByRole("button", { name: "Open two.jpg" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a link with a game's name shows that game's captures, and the filter can be changed after", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/captures" ? CAPTURES : undefined));
  await page.goto("/#/captures?game=Game%20Two%C2%AE");
  await expect(list(page).getByRole("button", { name: "Open two.jpg" })).toBeVisible();
  await expect(list(page).getByRole("button", { name: "Open one.jpg" })).toHaveCount(0);
  await page.getByRole("combobox", { name: /^Game/ }).selectOption("Game One");
  await expect(list(page).getByRole("button", { name: "Open one.jpg" })).toBeVisible();
  expect(errors).toEqual([]);
});
