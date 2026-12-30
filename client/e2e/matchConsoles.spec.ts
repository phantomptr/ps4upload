// Backup & Restore › Match another PS4, in a real browser against the made-up engine: what the
// other PS4 lacks is listed, what can't be copied is only offered from the person's own files, and
// copying asks the engine for exactly what was picked. No PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, watchErrors } from "./fixtures/engine";

const OTHER = { addr: "192.0.2.20", name: "Bedroom" };
const src = (path: string) => `ps4://${TEST_PS4.addr}/user/${path}`;
const part = (path: string, kind: string, version: string, size: number) => ({ src: src(path), kind, title: "", version, size });
const MATCH = {
  firmware: "9.00",
  free_bytes: 60e9,
  usb: ["/mnt/usb0"],
  games: [
    {
      title_id: "CUSA00001",
      name: "Pixel Harbor",
      state: "copy",
      size: 31e9,
      packages: [part("app/CUSA00001/app.pkg", "game", "01.00", 30e9), part("patch/CUSA00001/patch.pkg", "update", "01.04", 1e9)],
      left_out: [{ kind: "addon", title: "Skins", why: "locked" }],
    },
    {
      title_id: "CUSA00002",
      name: "Starfall Racers",
      state: "copy",
      size: 40e9,
      packages: [part("app/CUSA00002/app.pkg", "game", "01.00", 40e9)],
      left_out: [],
    },
    { title_id: "CUSA00003", name: "Amber Dunes", state: "install_again", why: "locked", size: 0, packages: [], left_out: [] },
    { title_id: "CUSA00004", name: "Quiet Valley", state: "install_again", why: "not_found", size: 0, packages: [], left_out: [] },
  ],
  users: [
    { user: "10000001", name: "Sam", to_user: "10000009", to_name: "Sam" },
    { user: "10000002", name: "Guest", to_user: null, to_name: null },
  ],
  saves: [
    { title_id: "CUSA00001", user: "10000001", state: "copy", slots: ["SLOT2"], size: 10e6 },
    { title_id: "CUSA00002", user: "10000001", state: "first_save", slots: ["AUTO", "SLOT1"], size: 22e6 },
    { title_id: "CUSA00002", user: "10000002", state: "no_user", slots: ["AUTO"], size: 9e6 },
  ],
};
const OWN = {
  titles: [
    {
      title_id: "CUSA00003",
      name: "Amber Dunes",
      copies: [{ path: "/pc/Amber Dunes.pkg", file: "Amber Dunes.pkg", kind: "game", title_id: "CUSA00003", size: 5e9 }],
      install_next: ["/pc/Amber Dunes.pkg"],
    },
  ],
};

async function open(page: Page, consoles = [TEST_PS4, OTHER]) {
  await page.addInitScript(
    (list) => localStorage.setItem("ps4upload.consoles.v1", JSON.stringify({ consoles: list, selected: list[0].addr })),
    consoles,
  );
  const sent: { path: string; body: Record<string, unknown> }[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/match") return { body: MATCH };
    if (path === "/api/collection/library") return { body: OWN };
    if (path === "/api/ps4/users") return { body: { users: [{ slot: 1, user_id: 0x10000009, name: "Sam", state: { account_id: "00000000000000aa" }, activated: false }] } };
    if (path === "/api/transfers") return { body: { transfers: ["t1", "t2"].map((id) => ({ id, addr: OTHER.addr, src: "/x", dest: "/y", state: "done" })) } };
    if (path === "/api/ps4/install/preflight") return { body: { free: 60e9, need: 5e9, ok: true, items: [{ path: "/pc/Amber Dunes.pkg", ok: true, checks: [{ check: "space", state: "ok" }] }] } };
    if (req.method() === "POST" && (path === "/api/queue" || path.startsWith("/api/ps4/match/"))) {
      const body = bodyOf(req);
      sent.push({ path, body });
      return path === "/api/queue"
        ? { status: 201, body: { id: `q${sent.length}`, console: OTHER.addr, addr: OTHER.addr, kind: "install", label: "x", status: "queued", request: {} } }
        : { body: { ok: true, transfers: ["t1", "t2"] } };
    }
    return undefined;
  });
  await page.goto("/#/console-backup?tab=match");
  return sent;
}

test("with one saved PS4 it asks for the other", async ({ page }) => {
  await open(page, [TEST_PS4]);
  await expect(page.getByText("Save your other PS4 in the app first.")).toBeVisible();
});

test("lists what the other PS4 lacks and copies only what is picked", async ({ page }) => {
  const { errors } = watchErrors(page);
  const sent = await open(page);
  const pane = page.getByTestId("console-match");
  await expect(pane.getByText("What Living room has that your other PS4 doesn't")).toBeVisible();
  await pane.getByRole("button", { name: "Compare" }).click();
  await expect(pane.getByText("Games (4)")).toBeVisible();
  expect(sent).toEqual([]);

  // Both don't fit together: said, and nothing can be sent.
  await pane.getByRole("checkbox", { name: "All that can be copied" }).check();
  await expect(pane.getByText(/Not enough space on Bedroom/)).toBeVisible();
  await expect(pane.getByRole("button", { name: "Copy games (2)" })).toBeDisabled();
  await pane.getByRole("checkbox", { name: /Starfall Racers/ }).uncheck();
  await pane.getByRole("button", { name: "Copy games (1)" }).click();
  await expect(pane.getByRole("status").first()).toContainText("In the queue: 1");
  expect(sent.map((s) => [s.body.addr, s.body.kind, s.body.label, s.body.request])).toEqual([
    [OTHER.addr, "install", "Pixel Harbor", { src: src("app/CUSA00001/app.pkg") }],
    [OTHER.addr, "install", "Pixel Harbor · Update 01.04", { src: src("patch/CUSA00001/patch.pkg") }],
  ]);

  // What can't be copied: only the one the Collection has is offered.
  const again = pane.getByTestId("match-again");
  await expect(again).toContainText("Works only on this PS4");
  await expect(again.getByRole("button", { name: "Install my copy" })).toHaveCount(1);
  await again.getByRole("button", { name: "Install my copy" }).click();
  await expect(again.getByRole("status")).toContainText("In the queue");
  expect(sent[2].body).toMatchObject({ addr: OTHER.addr, request: { src: "/pc/Amber Dunes.pkg" } });

  // Saves: the missing slot goes over; a game never saved there goes on the drive.
  const saves = pane.getByTestId("match-saves");
  await expect(saves.getByText("No user on Bedroom has the same account: Guest")).toBeVisible();
  await expect(saves.getByTestId("save-not-activated")).toHaveText(/^Sam · This user isn't activated/);
  await saves.getByRole("button", { name: "Copy saves (1)" }).click();
  await expect(saves.getByText("Saves copied to Bedroom: 1")).toBeVisible({ timeout: 15_000 });
  await saves.getByRole("button", { name: "Put on the USB drive (1)" }).click();
  await expect(saves.getByText(/Saves on the USB drive: 1\./)).toBeVisible({ timeout: 15_000 });
  const one = { addr: TEST_PS4.addr, to: OTHER.addr, user: "10000001" };
  expect(sent.slice(3)).toEqual([
    { path: "/api/ps4/match/saves", body: { ...one, title_id: "CUSA00001" } },
    { path: "/api/ps4/match/saves/usb", body: { ...one, title_id: "CUSA00002", usb: "/mnt/usb0" } },
  ]);
  expect(errors).toEqual([]);
});

test("copying saves goes on while another page is open", async ({ page }) => {
  const sent = await open(page);
  let done = false;
  await page.route("**/api/transfers", (route) =>
    route.fulfill({ json: { transfers: ["t1", "t2"].map((id) => ({ id, addr: OTHER.addr, src: "/x", dest: "/y", state: done ? "done" : "running" })) } }),
  );
  await page.getByRole("button", { name: "Compare" }).click();
  const saves = page.getByTestId("match-saves");
  await saves.getByRole("button", { name: "Copy saves (1)" }).click();
  await expect(saves.getByText("Saves copied: 0 of 1")).toBeVisible();
  await page.goto("/#/files");
  await expect(saves).toBeHidden();
  await page.goto("/#/console-backup?tab=match");
  // What was compared is still there, and the copy is still going.
  await expect(saves.getByText("Saves copied: 0 of 1")).toBeVisible();
  await expect(saves.getByRole("button", { name: "Stop after this one" })).toBeEnabled();
  done = true;
  await expect(saves.getByText("Saves copied to Bedroom: 1")).toBeVisible({ timeout: 15_000 });
  expect(sent.filter((s) => s.path === "/api/ps4/match/saves")).toHaveLength(1);
});

for (const width of [1280, 390]) {
  test(`the comparison fits ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 1900 });
    await open(page);
    await page.getByRole("button", { name: "Compare" }).click();
    await expect(page.getByText("Games (4)")).toBeVisible();
    await page.getByRole("checkbox", { name: /Pixel Harbor/ }).check();
    const wider = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    expect(wider).toBeLessThanOrEqual(0);
    const box = page.getByTestId("console-match");
    await box.screenshot({ path: `../output/playwright/match-consoles-${width}.png` });
  });
}

test("a new Compare offers a save again that is still missing there", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Compare" }).click();
  const saves = page.getByTestId("match-saves");
  await saves.getByRole("button", { name: "Copy saves (1)" }).click();
  await expect(saves.getByText("Saves copied to Bedroom: 1")).toBeVisible({ timeout: 15_000 });
  await saves.getByRole("button", { name: "Put on the USB drive (1)" }).click();
  await expect(saves.getByText(/Saves on the USB drive: 1\./)).toBeVisible({ timeout: 15_000 });
  await expect(saves.getByRole("button", { name: "Copy saves (1)" })).toHaveCount(0);
  await page.getByRole("button", { name: "Compare" }).click();
  await expect(saves.getByRole("button", { name: "Copy saves (1)" })).toBeVisible();
});
