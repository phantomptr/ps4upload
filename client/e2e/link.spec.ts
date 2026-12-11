// Install from a link in a real browser, against a made-up engine (no PS4, no web download).
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const LINK = "https://example.com/files/Game%20One.pkg";

test("a link goes through the checks onto the Install list", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  // The install goes on the engine's queue, which runs it.
  let queued: { kind?: string; request?: { src?: string } } | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/install/preflight") {
      const body = JSON.parse(req.postData() ?? "{}") as { paths: string[] };
      return {
        body: {
          ok: true,
          need: 1000,
          free: 5e9,
          items: body.paths.map((p) => ({ path: p, file: "Game One.pkg", ok: true, checks: [] })),
        },
      };
    }
    if (path === "/api/queue") {
      const item = (src: string) => ({
        id: "q1",
        console: "192.0.2.10",
        addr: "192.0.2.10",
        kind: "install",
        label: "Game One.pkg",
        status: "running",
        phase: "installing",
        request: { src },
        runs: 1,
        info: { type: "PS4GD", size: 1000 },
        progress: { transferred: 400, length: 1000 },
      });
      if (req.method() === "POST") {
        queued = JSON.parse(req.postData() ?? "{}");
        return { status: 201, body: item(queued?.request?.src ?? "") };
      }
      return { body: { items: queued ? [item(queued.request?.src ?? "")] : [], consoles: [] } };
    }
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");

  const field = page.getByLabel("Link to a .pkg file (http or https)");
  await field.fill("example.com/game.pkg");
  await page.getByRole("button", { name: "Add to the list", exact: true }).last().click();
  await expect(page.getByText("That isn't a web link.", { exact: false })).toBeVisible();

  await field.fill(LINK);
  await page.getByRole("button", { name: "Add to the list", exact: true }).last().click();
  await expect(page.getByText("Game One.pkg", { exact: true }).first()).toBeVisible();
  await expect.poll(() => queued).toMatchObject({ kind: "install", request: { src: LINK } });
  expect(errors).toEqual([]);
});
