// Send helper finds nothing on port 9021 (the engine's 502 `loader_closed`), against the made-up
// engine (fixtures/engine.ts): every place that sends it says how to start the ELF loader, "Start the
// ELF loader with GoldHEN" sends the one for the PS4's firmware to 9090, then the helper to 9021,
// where no release knows the firmware it is PS4Upload's own build, and past that it points to nexHEN. No engine runs and no PS4 is
// contacted.
import { expect, test, type Page, type Request } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

const CLOSED = { status: 502, body: { error: `connect ${TEST_PS4.addr}:9021: Connection refused`, reason: "loader_closed" } };
const elfldr = (tag: string) => ({
  id: "elfldr",
  name: "elfldr",
  host: "github.com",
  owner: "ps4-payload-dev",
  repo: "elfldr",
  current: { tag, file: "elfldr.elf", path: `/data/payloads/elfldr/${tag}/elfldr.elf`, size: 40960, downloaded_at: 1767225600 },
  versions: [],
});
/** PS4Upload's own build, where the engine puts it. */
const OWN = "/data/elf-loader/elfldr.elf";
const portOf = (req: Request) => new URL(req.url()).searchParams.get("port");

interface Ps4 {
  /** What it says of itself on the network; none: it is not found. */
  firmware?: string;
  /** Its helper's answer; not running when left out. */
  status?: Record<string, unknown>;
  /** The ELF loader kept on this computer, if any. */
  kept?: string;
  /** GoldHEN's port is closed too. */
  no9090?: boolean;
  /** An older GoldHEN: it takes an ELF and never starts it; only raw code opens port 9021. */
  rawOnly?: boolean;
}

/** A PS4 with nothing on 9021 until an ELF loader went to 9090. */
async function closedPs4(page: Page, ps4: Ps4) {
  const seen = { helper: [] as (string | null)[], loader: [] as Record<string, unknown>[], downloads: [] as unknown[], own: 0 };
  await mockEngine(page, (path, req): Answer | undefined => {
    if (path === "/api/version") return { body: { name: "ps4upload-engine", version: "0.0.36" } };
    if (path === "/api/ps4/status") return { body: ps4.status ?? { ok: false } };
    if (path === "/api/consoles/discover") {
      return { body: { consoles: ps4.firmware ? [{ addr: TEST_PS4.addr, name: "PS4-123", firmware: ps4.firmware, helper_running: false }] : [] } };
    }
    if (path === "/api/payload/send") {
      seen.helper.push(portOf(req));
      const started = ps4.rawOnly ? seen.loader.some((sent) => sent.raw === true) : seen.loader.length > 0;
      return started ? { body: { ok: true, bytes: 1, helper: true } } : CLOSED;
    }
    if (path === "/api/payloads/sources") return { body: { sources: ps4.kept ? [elfldr(ps4.kept)] : [] } };
    if (path === "/api/payloads/sources/elfldr/download") {
      const tag = bodyOf(req).tag as string | undefined;
      seen.downloads.push(tag ?? null);
      return { body: elfldr(tag ?? "v0.7") };
    }
    if (path === "/api/payloads/elf-loader") {
      seen.own += 1;
      return { body: { path: OWN, size: 199984, sha256: "" } };
    }
    if (path === "/api/ps4/payloads/send") {
      if (ps4.no9090) return CLOSED;
      seen.loader.push(bodyOf(req));
      return { body: { ok: true, bytes: 40960, port: 9090, helper: false } };
    }
    return undefined;
  });
  return seen;
}

const card = (page: Page) => page.getByTestId("loader-closed");
const start = (page: Page) => card(page).getByRole("button", { name: "Start the ELF loader with GoldHEN" });
const pathOf = (tag: string) => `/data/payloads/elfldr/${tag}/elfldr.elf`;

test("Connection: nothing on 9021 starts the ELF loader through GoldHEN, then sends the helper", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  const seen = await closedPs4(page, { firmware: "9.00" });
  await openScreen(page, "/connection", "Consoles");
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(card(page)).toContainText("Nothing answered on port 9021: no ELF loader runs on the PS4.");
  await expect(card(page)).toContainText("With nexHEN: wait until its notifications stop");
  await expect(card(page).getByRole("link", { name: "Help" })).toHaveAttribute("href", /faq\?item=loader/);
  // The helper itself is never offered to GoldHEN's port.
  await expect(card(page).getByRole("button", { name: /9090/ })).toHaveCount(0);
  await start(page).click();
  await expect(page.getByText("Helper sent", { exact: false })).toBeVisible({ timeout: 15000 });
  expect(seen.downloads).toEqual([null]);
  expect(seen.loader).toEqual([{ addr: TEST_PS4.addr, path: pathOf("v0.7"), port: 9090 }]);
  expect(seen.helper).toEqual(["9021", "9021"]);
  await expect(card(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("an older GoldHEN starts raw code only: the ELF loader goes again as a .bin file by itself, and that way first from then on", async ({ page }) => {
  test.setTimeout(60000);
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  const seen = await closedPs4(page, { firmware: "9.00", kept: "v0.7", rawOnly: true });
  await openScreen(page, "/connection", "Consoles");
  await page.getByRole("button", { name: "Send helper" }).click();
  await start(page).click();
  // Port 9021 stays closed after the ELF: no question, the same file goes once more as raw code.
  await expect(page.getByText("Helper sent", { exact: false })).toBeVisible({ timeout: 30000 });
  expect(seen.loader).toEqual([
    { addr: TEST_PS4.addr, path: pathOf("v0.7"), port: 9090 },
    { addr: TEST_PS4.addr, path: pathOf("v0.7"), port: 9090, raw: true },
  ]);
  expect(seen.helper).toEqual(["9021", "9021", "9021"]);
  await expect(card(page)).toHaveCount(0);
  const kept = await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.payloads.v1") ?? "{}") as { said?: Record<string, unknown> });
  expect(kept.said?.[TEST_PS4.addr]).toEqual({ runs: "goldhen", form: "raw" });
  expect(errors).toEqual([]);
});

test("said once that GoldHEN runs there, one press on Home starts the ELF loader and sends the helper", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  const seen = await closedPs4(page, { firmware: "9.00", kept: "v0.7" });
  await openScreen(page, "/connection", "Consoles");
  await page.getByTestId("loader-port-row-toggle").click();
  await page.getByTestId("loader-host").getByLabel("GoldHEN").check();
  await expect(page.getByText("the app starts the ELF loader through GoldHEN first")).toBeVisible();
  expect(seen.helper).toEqual([]);
  expect(seen.loader).toEqual([]);
  await openScreen(page, "/home", "Home");
  const panel = page.getByTestId("home-console");
  await panel.getByRole("button", { name: "Send helper" }).click();
  // Each step is said, and no question comes up on the way.
  await expect(panel.getByTestId("helper-send-step")).toHaveAttribute("data-step", "loader_wait");
  await expect(panel.getByTestId("helper-send-step")).toContainText("Helper sent", { timeout: 15000 });
  await expect(panel.getByRole("button", { name: "Waiting for the helper" })).toBeDisabled();
  await expect(card(page)).toHaveCount(0);
  expect(seen.loader).toMatchObject([{ path: pathOf("v0.7"), port: 9090 }]);
  expect(seen.helper).toEqual(["9021", "9021"]);
  expect(errors).toEqual([]);
});

test("a port of one's own that is closed offers port 9021", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  const seen = await closedPs4(page, { firmware: "9.00" });
  await page.addInitScript((addr) => window.localStorage.setItem("ps4upload.payloads.v1", JSON.stringify({ helperPorts: { [addr]: 9100 } })), TEST_PS4.addr);
  await openScreen(page, "/home", "Home");
  const panel = page.getByTestId("home-console");
  await panel.getByRole("button", { name: "Send helper" }).click();
  await expect(panel.getByTestId("helper-port-closed")).toContainText("Nothing answered on port 9100, so nothing was sent.");
  await panel.getByRole("button", { name: "Send it to port 9021" }).click();
  await expect(card(page)).toBeVisible();
  expect(seen.helper).toEqual(["9100", "9021"]);
  expect(errors).toEqual([]);
});

test("Connection: an old firmware gets v0.4, not the newer copy kept here", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  const seen = await closedPs4(page, { firmware: "5.05", kept: "v0.7" });
  await openScreen(page, "/connection", "Consoles");
  await page.getByRole("button", { name: "Send helper" }).click();
  await start(page).click();
  await expect(page.getByText("Helper sent", { exact: false })).toBeVisible({ timeout: 15000 });
  expect(seen.downloads).toEqual(["v0.4"]);
  expect(seen.loader).toMatchObject([{ path: pathOf("v0.4"), port: 9090 }]);
  expect(errors).toEqual([]);
});

test("Connection: a firmware that is not known is asked for, never guessed", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  const seen = await closedPs4(page, { no9090: true });
  await openScreen(page, "/connection", "Consoles");
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(card(page).getByTestId("loader-firmware")).toContainText("Which firmware is on the PS4?");
  await expect(start(page)).toHaveCount(0);
  await card(page).getByRole("button", { name: "13.52 – 14.04" }).click();
  await expect(card(page)).toContainText("the app uses its own build of it");
  await expect(start(page)).toBeEnabled();
  await card(page).getByRole("button", { name: "Another firmware" }).click();
  await expect(card(page).getByTestId("loader-needs-nexhen")).toBeVisible();
  await expect(start(page)).toHaveCount(0);
  await card(page).getByRole("button", { name: "6.50 – 13.50" }).click();
  await start(page).click();
  // GoldHEN's port is closed too: how to open it.
  await expect(card(page).getByRole("alert")).toContainText("GoldHEN's BinLoader server is off");
  expect(seen.helper).toEqual(["9021"]);
  expect(errors).toEqual([]);
});

// #188: an update, so an older helper answers, and nothing listens on 9021.
for (const where of ["the update banner", "Connection"] as const) {
  const sendFrom = async (page: Page) => {
    if (where === "Connection") {
      await openScreen(page, "/connection", "Consoles");
      await page.getByRole("button", { name: "Send helper" }).click();
    } else {
      await openScreen(page, "/files", "Files");
      await page.getByTestId("helper-update-now").click();
    }
  };

  test(`An older helper runs: ${where} starts the ELF loader, and the update goes to 9021`, async ({ page }) => {
    const { errors, allow } = watchErrors(page);
    allow(/status of 502/);
    await seedConsole(page);
    const seen = await closedPs4(page, { status: { ok: true, version: "0.0.33", paired: true, firmware: "9.00" }, kept: "v0.7" });
    await sendFrom(page);
    await start(page).click();
    await expect(card(page)).toHaveCount(0, { timeout: 15000 });
    await expect(page.getByText("Helper sent", { exact: false }).first()).toBeVisible({ timeout: 15000 });
    expect(seen.downloads).toEqual([]);
    expect(seen.loader).toMatchObject([{ path: pathOf("v0.7"), port: 9090 }]);
    expect(seen.helper).toEqual(["9021", "9021"]);
    expect(errors).toEqual([]);
  });

  test(`An older helper on firmware 14.00: ${where} starts our own ELF loader`, async ({ page }) => {
    const { errors, allow } = watchErrors(page);
    allow(/status of 502/);
    await seedConsole(page);
    const seen = await closedPs4(page, { status: { ok: true, version: "0.0.33", paired: true, firmware: "14.00" }, kept: "v0.7" });
    await sendFrom(page);
    await expect(card(page)).toContainText("Users report that it works on 13.52 and 14.02");
    await start(page).click();
    await expect(page.getByText("Helper sent", { exact: false }).first()).toBeVisible({ timeout: 15000 });
    await expect(card(page)).toHaveCount(0);
    expect(seen.own).toBe(1);
    expect(seen.downloads).toEqual([]);
    expect(seen.loader).toMatchObject([{ path: OWN, port: 9090 }]);
    expect(seen.helper).toEqual(["9021", "9021"]);
    expect(errors).toEqual([]);
  });

  test(`An older helper on firmware 14.50: ${where} points to nexHEN and sends nothing`, async ({ page }) => {
    const { errors, allow } = watchErrors(page);
    allow(/status of 502/);
    await seedConsole(page);
    const seen = await closedPs4(page, { status: { ok: true, version: "0.0.33", paired: true, firmware: "14.50" }, kept: "v0.7" });
    await sendFrom(page);
    await expect(card(page).getByTestId("loader-needs-nexhen")).toContainText("Use nexHEN instead");
    await expect(start(page)).toHaveCount(0);
    expect(seen.loader).toEqual([]);
    expect(seen.downloads).toEqual([]);
    expect(seen.helper).toEqual(["9021"]);
    expect(errors).toEqual([]);
  });
}
