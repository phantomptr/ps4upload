// A package in parts on the PS4, in a real browser against the made-up engine: Install on its first
// part in Files, a later part says where to press instead, and a part that is missing is named. No
// engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { bodyOf, mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

const GIB = 1024 ** 3;
const file = (name: string, size: number) => ({ name, kind: "file", size, mtime: 1765000000 });
const LIST = {
  path: "/mnt/usb0",
  entries: [file("Game_0.pkg", 4 * GIB), file("Game_1.pkg", 4 * GIB), file("Game_2.pkg", GIB), file("Own_1.pkg", GIB), file("Own_0.pkg", GIB), file("Set.pkg.001", GIB), file("Set.pkg.002", GIB)],
  more: false,
};
const item = (extra: object) => ({
  id: "q1",
  console: "192.0.2.10",
  addr: "192.0.2.10",
  kind: "install",
  label: "Game_0.pkg",
  request: { path: "/mnt/usb0/Game_0.pkg" },
  runs: 1,
  added_at_ms: 1,
  ...extra,
});

async function open(page: Page) {
  await seedConsole(page);
  const queue: Record<string, unknown>[] = [];
  const added: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return { body: LIST };
    if (path === "/api/ps4/packages/names") {
      // Own_1.pkg has a header of its own; the parts have none.
      return String(bodyOf(req).path).includes("Own_1")
        ? { body: { kind: "game", title_id: "CUSA00002", names: [] } }
        : { status: 400, body: { reason: "not_a_package", code: "not_a_package", error: "this is not a PS4 package" } };
    }
    if (path === "/api/queue" && req.method() === "POST") {
      added.push(bodyOf(req).request);
      return { status: 201, body: item({ status: "queued" }) };
    }
    if (path === "/api/queue") return { body: { items: queue, consoles: [] } };
    if (path === "/api/ps4/packages")
      return {
        body: {
          packages: [
            {
              path: "/mnt/usb0/Game_0.pkg",
              file: "Game_0.pkg",
              drive: "/mnt/usb0",
              size: 9 * GIB,
              title_id: "CUSA00001",
              title: "Pixel Harbor",
              kind: "game",
              version: "01.00",
              content_type: "PS4GD",
              on_ps4: "not_installed",
              parts: ["/mnt/usb0/Game_0.pkg", "/mnt/usb0/Game_1.pkg", "/mnt/usb0/Game_2.pkg"],
            },
          ],
        },
      };
    return undefined;
  });
  return { queue, added };
}

test("Install takes the first part, and a later one says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  const { added } = await open(page);
  await page.goto("/#/files?path=%2Fmnt%2Fusb0");
  await page.getByRole("button", { name: "Install Game_0.pkg" }).click();
  await expect(page.getByText(/Game_0\.pkg/).first()).toBeVisible();
  await expect.poll(() => added).toEqual([{ path: "/mnt/usb0/Game_0.pkg" }]);
  await page.getByRole("button", { name: "Install Game_1.pkg" }).click();
  await expect(page.getByText("Part of a split package: it installs with its first part")).toBeVisible();
  // One that only looks like a part is a package of its own.
  await page.getByRole("button", { name: "Install Own_1.pkg" }).click();
  await expect.poll(() => added).toHaveLength(2);
  expect(added[1]).toEqual({ path: "/mnt/usb0/Own_1.pkg" });
  // A set counted from .001: its first part installs, a later one has no such button.
  await expect(page.getByRole("button", { name: "Install Set.pkg.002" })).toHaveCount(0);
  await page.getByRole("button", { name: "Install Set.pkg.001" }).click();
  await expect.poll(() => added).toHaveLength(3);
  expect(added[2]).toEqual({ path: "/mnt/usb0/Set.pkg.001" });
  // (The browser itself notes the engine's 400 for the later part.)
  expect(errors.filter((e) => !e.includes("400"))).toEqual([]);
});

for (const width of [1280, 390]) {
  test(`the missing part is named, at ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 1700 });
    const { queue } = await open(page);
    queue.push(
      item({ status: "failed", code: "part_missing", error: "a part of this package is missing: Game_2.pkg", info: {}, progress: {} }),
    );
    await page.goto("/#/send");
    await expect(page.getByText(/A part of this package is missing: Game_2\.pkg/).first()).toBeVisible();
    await page.screenshot({ path: `../output/playwright/package-parts-${width}.png`, fullPage: true });
  });
}
