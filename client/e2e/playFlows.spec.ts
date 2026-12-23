// Play's own dead ends, against the made-up engine: a stream asked for on Home with another tab open
// last, a pairing or a picture size the PS4 refuses. No engine runs and no console is contacted.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

/** A paired PS4: each start is written down and answered with a stream, or refused with `refuse`. */
async function paired(page: Page, o: { refuse?: { code: string; error: string } } = {}) {
  const starts: Record<string, unknown>[] = [];
  const rooms: string[] = [];
  let status: Record<string, unknown> = { registered: true, nickname: "PS4-123", session: "idle", users: [{ id: "0a1b2c3d", name: "Sam", chosen: true }] };
  await mockEngine(page, (path, req) => {
    if (/\/join\/(open|invite)/.test(path)) rooms.push(path);
    if (path === "/api/ps4/rp/status") return { body: status };
    if (path === "/api/ps4/rp/start") {
      starts.push(bodyOf(req));
      status = { ...status, session: "streaming", session_id: starts.length };
      return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    }
    return undefined;
  });
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    if (!o.refuse) return ws.send(JSON.stringify({ stage: "streaming" }));
    status = { ...status, session: "idle", ...o.refuse };
    ws.send(JSON.stringify({ stage: "idle", error: o.refuse.error }));
    void ws.close();
  });
  return { starts, rooms };
}

for (const lastTab of ["mine", "device", "together"])
  test(`Play on Home starts the stream on its own tab (last tab: ${lastTab})`, async ({ page }) => {
    const { errors } = watchErrors(page);
    await seedConsole(page);
    await page.addInitScript((tab) => window.localStorage.setItem("ps4upload.play.tab", tab), lastTab);
    const { starts, rooms } = await paired(page);
    await openScreen(page, "/home", "Home");
    await page.getByTestId("home-play-start").click();
    await expect.poll(() => starts.length).toBe(1);
    await expect(page.getByRole("radio", { name: "Play here" })).toBeChecked();
    await expect(page.getByTestId("rp-stop")).toBeVisible();
    await expect(page.getByTestId("play-room-here")).toHaveCount(0);
    expect(rooms).toEqual([]);
    expect(errors).toEqual([]);
  });

test("a pairing the PS4 refuses: Pair again opens the pair step, and Home asks for it too", async ({ page }) => {
  await seedConsole(page);
  await paired(page, { refuse: { code: "keys", error: "refused" } });
  await openScreen(page, "/play", "Play");
  await page.getByTestId("rp-start").click();
  await page.getByTestId("rp-err-pair-again").click();
  await expect(page.locator('[data-step="pair"]')).toHaveAttribute("data-state", "todo");
  await expect(page.getByTestId("play-setup-pair-stale")).toBeVisible();
  await expect(page.getByText("Play is ready")).toHaveCount(0);
  await openScreen(page, "/home", "Home");
  await expect(page.getByTestId("home-play")).toHaveAttribute("data-state", "setup");
});

test("a refused picture size offers 720p in one press, for that stream only", async ({ page }) => {
  await seedConsole(page);
  const { starts } = await paired(page, { refuse: { code: "video_refused", error: "Nagare: AvCap" } });
  await openScreen(page, "/play", "Play");
  await page.getByLabel("Picture", { exact: true }).selectOption("1920x1080");
  await page.getByTestId("rp-start").click();
  await page.getByTestId("rp-err-start-720").click();
  await expect.poll(() => starts.map((s) => s.height)).toEqual([1080, 720]);
  // Tried and refused too: not offered again. Settings still say 1080p.
  await expect(page.getByText("The PS4 refused that picture size.", { exact: false })).toBeVisible();
  await expect(page.getByTestId("rp-err-start-720")).toHaveCount(0);
  await expect(page.getByLabel("Picture", { exact: true })).toHaveValue("1920x1080");
  expect(TEST_PS4.addr).toBe(starts[0].addr);
});
