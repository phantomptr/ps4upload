// What was added from the second look beside the sibling app: the games check, the stream in a
// small window, the install history, what a folder upload changes, saves by user. Against the
// made-up engine (fixtures/engine.ts): no engine runs and no console is contacted.
import { expect, test } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, TEST_PS4, watchErrors } from "./fixtures/engine";

test("Check the games lists what is broken and clears a kind after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let fixed: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/games") return { body: { games: [{ title_id: "CUSA00002", name: "Gone Game", version: "01.00", kind: "game", size: 1 }] } };
    if (path === "/api/ps4/health/scan")
      return {
        body: {
          findings: fixed
            ? []
            : [
                { id: "broken_entry:CUSA00002", kind: "broken_entry", severity: "warn", title_id: "CUSA00002", message: "", fix: "uninstall" },
                { id: "broken_entry:CUSA00009", kind: "broken_entry", severity: "warn", title_id: "CUSA00009", message: "", fix: null },
              ],
        },
      };
    if (path === "/api/ps4/health/fix") {
      fixed = bodyOf(req);
      return { body: { results: [{ id: "broken_entry:CUSA00002", ok: true, fix: "uninstall" }] } };
    }
    return undefined;
  });
  await openScreen(page, "/games", "Games");
  const card = page.getByTestId("games-check");
  await page.getByRole("button", { name: "Check the games" }).click();
  await expect(card.getByText("Gone Game (CUSA00002)")).toBeVisible();
  // One on a drive that is not connected has no button.
  await expect(card.getByText("CUSA00009")).toBeVisible();
  await expect(card.getByRole("button")).toHaveCount(1);
  await card.getByRole("button", { name: "Uninstall" }).click();
  const ask = page.getByTestId("confirm-dialog");
  await expect(ask).toContainText("Gone Game (CUSA00002)");
  expect(fixed).toBeNull();
  await ask.getByRole("button", { name: "Uninstall" }).click();
  await expect(card.getByText("Removed: 1.")).toBeVisible();
  expect(fixed).toEqual({ addr: TEST_PS4.addr, ids: ["broken_entry:CUSA00002"] });
  expect(errors).toEqual([]);
});

test("leaving Play keeps the stream in a small window; a tap goes back, × hides it", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/rp/status" ? { body: { registered: true, nickname: "PS4-123", session: "streaming", session_id: 1 } } : undefined,
  );
  let opened = 0;
  let closed = 0;
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    opened++;
    ws.onClose(() => void closed++);
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
  await openScreen(page, "/play", "Play");
  await page.getByRole("button", { name: "Show it here" }).click();
  await expect(page.getByTestId("rp-stage").getByTestId("rp-canvas")).toBeVisible();
  await expect(page.getByTestId("rp-mini")).toHaveCount(0);
  const nav = page.getByRole("navigation", { name: "Main" });
  await nav.getByRole("link", { name: "Files", exact: true }).click();
  const mini = page.getByTestId("rp-mini");
  await expect(mini.getByTestId("rp-canvas")).toBeVisible();
  // Dragged to the top left, it stays there.
  const box = (await mini.boundingBox())!;
  await page.mouse.move(box.x + 60, box.y + box.height - 20);
  await page.mouse.down();
  await page.mouse.move(200, 120, { steps: 5 });
  await page.mouse.up();
  await expect(mini).toHaveAttribute("data-corner", "tl");
  await mini.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("rp-stage").getByTestId("rp-canvas")).toBeVisible();
  await expect(mini).toHaveCount(0);
  expect([opened, closed]).toEqual([1, 0]);
  await nav.getByRole("link", { name: "Save Data", exact: true }).click();
  await mini.getByTestId("rp-mini-close").click();
  await expect(mini).toHaveCount(0);
  // Hidden, not stopped: the bar on every screen still has it.
  await expect(page.getByTestId("rp-banner")).toBeVisible();
  expect(closed).toBe(0);
  expect(errors).toEqual([]);
});

test("the install history stays after the list is cleared", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/install/history"
      ? {
          body: {
            runs: [
              { id: "2", addr: TEST_PS4.addr, source: "stream", src: "/pkgs/Game.pkg", state: "done", kind: "PS4GD", size: 1e9, started_at_ms: 1765000000000, finished_at_ms: 1765000100000 },
              { id: "1", addr: TEST_PS4.addr, source: "link", src: "http://x/Other%20Game.pkg?a=1", state: "failed", reason: "no_space", error: "full", started_at_ms: 1764000000000 },
            ],
          },
        }
      : undefined,
  );
  await openScreen(page, "/send", "Upload & Install");
  const list = page.getByTestId("install-history");
  await expect(list.getByText("Game.pkg", { exact: true })).toBeVisible();
  await expect(list.getByText("Other Game.pkg")).toBeVisible();
  await expect(list.getByText("Failed")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a folder over one further down the list still asks, and says what it changes", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    const u = new URL(req.url());
    if (path === "/api/ps4/fs/list") {
      const at = Number(u.searchParams.get("offset"));
      const first = Array.from({ length: 200 }, (_, i) => ({ name: `a${i}.bin`, kind: "file", size: 1, mtime: 0 }));
      return at === 0
        ? { body: { path: "/data", entries: first, more: true } }
        : { body: { path: "/data", entries: [{ name: "zgame", kind: "dir", size: 0, mtime: 0 }], more: false } };
    }
    if (path === "/api/ps4/fs/diff")
      return { body: { new: [{ path: "n", size: 1 }], changed: [{ path: "eboot.bin", size: 5, ps4_size: 4 }], only_on_ps4: [], same: 7, bytes_to_send: 6, truncated: false } };
    return undefined;
  });
  await openScreen(page, "/files?path=/data", "Files");
  await expect(page.getByText("a0.bin")).toBeVisible();
  await page.getByRole("button", { name: "Other ways to add" }).click();
  await page.getByTestId("files-add-by-path").click();
  await page.getByRole("dialog").getByRole("textbox").fill("/home/me/zgame");
  await page.getByRole("button", { name: "Upload here" }).click();
  await expect(page.getByTestId("folder-diff")).toContainText("New: 1. Different on the PS4, replaced: 1. Same size: 7.");
  await page.getByRole("button", { name: "Leave these out" }).click();
  await expect(page.getByTestId("folder-diff")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a game's page leads to its saves, named by user and with their last backup", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const save = (user: string, title_id: string) => ({ user, title_id, size: 1, saves: [{ name: "S", size: 1, complete: true }] });
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") return { body: { titles: [save("10000001", "CUSA00001"), save("10000002", "CUSA00002")] } };
    if (path === "/api/ps4/saves/backups")
      return { body: { dir: "/b", backups: [{ title_id: "CUSA00001", folder: "/b/x", created: "20200101-000000", auto: true, before_restore: false, console: TEST_PS4.addr, users: [], files: 1, bytes: 1 }] } };
    return undefined;
  });
  await openScreen(page, "/saves?game=CUSA00001", "Save Data");
  await expect(page.getByText("Backed up", { exact: false }).first()).toBeVisible();
  await expect(page.getByText("CUSA00002", { exact: true })).toHaveCount(0);
  await page.getByRole("searchbox").fill("");
  await expect(page.getByText("Not backed up yet")).toBeVisible();
  const who = page.getByRole("combobox", { name: "Users" });
  await who.selectOption({ label: "Player" });
  await expect(page.getByText("Not backed up yet")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("an undo of a user's activation that fails says so, and it stays", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/users/backups")
      return { body: { backups: [{ name: "1-slot1.json", taken_unix_ms: 1765000000000, slot: 1, user: "Player", account_id_written: "0123456789abcdef", before: { account_id: null } }] } };
    if (path === "/api/ps4/users/restore") return { status: 500, body: { error: "something broke", reason: "internal" } };
    return undefined;
  });
  await openScreen(page, "/accounts", "Accounts");
  await page.getByRole("button", { name: "Undo" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Undo" }).click();
  const why = page.getByText("The app's engine ran into a problem.");
  await expect(why).toBeVisible();
  await page.waitForTimeout(500);
  await expect(why).toBeVisible();
});

test("the web UI over plain http says why Play has no picture, and Copy works", async ({ page }) => {
  await seedConsole(page);
  await page.addInitScript(() => {
    Object.defineProperty(window, "isSecureContext", { value: false });
    Object.defineProperty(Navigator.prototype, "clipboard", { value: undefined, configurable: true });
    document.addEventListener("copy", () => ((window as unknown as { copied: string }).copied = String(document.getSelection() || (document.activeElement as HTMLTextAreaElement)?.value)));
  });
  await mockEngine(page, (path) => (path === "/api/ps4/rp/status" ? { body: { registered: true, nickname: "x", session: "idle" } } : undefined));
  await openScreen(page, "/play", "Play");
  await expect(page.getByTestId("rp-insecure-page")).toContainText("PS4UPLOAD_HTTPS=1");
  await openScreen(page, "/accounts", "Accounts");
  await page.evaluate(() => navigator.clipboard.writeText("hello"));
  expect(await page.evaluate(() => (window as unknown as { copied: string }).copied)).toBe("hello");
});
