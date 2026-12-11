// What only the apps can do, with a stand-in for the app's side (a browser has neither): the
// Android app's own file window and "Send to PS4Upload", and adding PS4Upload to a coding agent
// from MCP & API. No engine runs, no PS4 is contacted, and no agent's settings are touched.
import { expect, test, type Page } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

/** The app's side: `commands` answers its calls, and every call is kept in `window.__calls`. */
async function appBridge(page: Page, commands: Record<string, unknown>): Promise<void> {
  await page.addInitScript((answers) => {
    const w = window as unknown as Record<string, unknown>;
    const calls: unknown[] = [];
    w.__calls = calls;
    w.__answers = answers;
    w.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      transformCallback: () => 0,
      unregisterCallback: () => {},
      convertFileSrc: (p: string) => p,
      invoke: async (cmd: string, args: unknown) => {
        calls.push([cmd, args]);
        return (w.__answers as Record<string, unknown>)[cmd] ?? null;
      },
    };
  }, commands);
}

test.describe("the Android app", () => {
  test.use({ userAgent: "Mozilla/5.0 (Linux; Android 15; Pixel) AppleWebKit/537.36 Chrome/134.0 Mobile Safari/537.36", viewport: { width: 412, height: 900 } });

  async function android(page: Page, granted: boolean, shared: unknown[] = []): Promise<{ checked: unknown[] }> {
    const seen: { checked: unknown[] } = { checked: [] };
    await page.addInitScript(
      ([ok, items]) => {
        const w = window as unknown as Record<string, unknown>;
        let allowed = ok;
        let queue = items as unknown[];
        w.PS4UploadStorage = {
          usesPrompt: () => false,
          granted: () => allowed,
          request: () => (allowed = true),
          roots: () => JSON.stringify(["/storage/emulated/0", "/storage/AB12-34CD"]),
        };
        w.PS4UploadShare = {
          take: () => {
            const out = JSON.stringify(queue);
            queue = [];
            return out;
          },
        };
      },
      [granted, shared] as const,
    );
    await appBridge(page, { opened_files_take: [], open_links_take: [] });
    await seedConsole(page);
    await mockEngine(page, (path, req) => {
      if (path === "/api/ps4/install/preflight") seen.checked.push(bodyOf(req).paths);
      if (path !== "/api/local/list") return undefined;
      const at = new URL(req.url()).searchParams.get("path");
      const entries =
        at === "/storage/emulated/0"
          ? [
              { name: "Download", kind: "dir", size: 0, mtime: 1 },
              { name: "photo.jpg", kind: "file", size: 9, mtime: 1 },
            ]
          : [{ name: "Game.pkg", kind: "file", size: 5_000_000_000, mtime: 1 }];
      return { body: { path: at, parent: "/", entries, truncated: false } };
    });
    return seen;
  }

  test("picks a package where it is, after asking once for the phone's files", async ({ page }) => {
    const { errors } = watchErrors(page);
    const seen = await android(page, false);
    await openScreen(page, "/send", "Upload & Install");
    await page.getByRole("button", { name: "Choose .pkg files" }).click();
    await expect(page.getByTestId("phone-files-grant")).toBeVisible();
    await page.getByTestId("phone-files-allow").click();
    await page.getByRole("button", { name: "Retry" }).click();
    const files = page.getByTestId("phone-files");
    // Only folders and packages show; the storage is the top.
    await expect(files.getByText("photo.jpg")).toHaveCount(0);
    await expect(files.getByRole("button", { name: "Up" })).toBeDisabled();
    await files.getByRole("button", { name: "Download" }).click();
    await files.getByRole("button", { name: /Game\.pkg/ }).click();
    await page.getByRole("button", { name: "Add 1" }).click();
    // Into Install's checks, by its own path.
    await expect(page.getByRole("dialog", { name: "Before installing" })).toBeVisible();
    expect(seen.checked).toContainEqual(["/storage/emulated/0/Download/Game.pkg"]);
    const calls = await page.evaluate(() => (window as unknown as { __calls: [string][] }).__calls.map((c) => c[0]));
    expect(calls).not.toContain("picked_stage");
    expect(errors).toEqual([]);
  });

  test("a shared link and package land on Install's checks, and a picture does not", async ({ page }) => {
    const seen = await android(page, true, [
      { kind: "text", value: "Look: https://example.com/a/Shared.pkg!" },
      { kind: "path", value: "/storage/emulated/0/Download/Game.pkg", name: "Game.pkg" },
      { kind: "path", value: "/storage/emulated/0/DCIM/photo.jpg", name: "photo.jpg" },
    ]);
    await page.goto("/#/home");
    await expect(page.getByRole("dialog", { name: "Before installing" })).toBeVisible();
    await expect.poll(() => seen.checked.at(-1)).toEqual(["https://example.com/a/Shared.pkg", "/storage/emulated/0/Download/Game.pkg"]);
    await expect(page.getByText("This is none of those.", { exact: false })).toBeVisible();
    await expect(page).toHaveURL(/#\/send/);
  });
});

test("an agent left on the old port is pointed out, and fixed only when its button is pressed", async ({ page }) => {
  const agent = (over: Record<string, unknown>) => ({
    agent: "codex",
    found: true,
    configured: true,
    saved_url: "http://127.0.0.1:19123/mcp",
    expected_url: "http://127.0.0.1:19310/mcp",
    can_remove: true,
    read_failed: false,
    ...over,
  });
  await appBridge(page, {
    agent_mcp_status: [agent({}), agent({ agent: "claude-code", found: false, configured: false, saved_url: null })],
    agent_mcp_add: agent({ saved_url: "http://127.0.0.1:19310/mcp" }),
    agent_mcp_bridge_path: "/opt/ps4upload-engine",
  });
  await seedConsole(page);
  await mockEngine(page);
  await page.goto("/#/home");
  await expect(page.getByText("An agent still has the engine's old address", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Open", exact: true }).click();
  const card = page.getByTestId("mcp-agent-codex");
  await expect(card.getByText("Points elsewhere")).toBeVisible();
  await expect(page.getByTestId("mcp-agent-claude-code").getByText("Not found on this computer")).toBeVisible();
  const changes = () =>
    page.evaluate(() => (window as unknown as { __calls: [string][] }).__calls.map((c) => c[0]).filter((c) => /^agent_mcp_(add|remove)$/.test(c)));
  expect(await changes()).toEqual([]);
  await card.getByRole("button", { name: "Update" }).click();
  await expect(card.getByText("Added")).toBeVisible();
  expect(await changes()).toEqual(["agent_mcp_add"]);
});
