// Send helper finds nothing on port 9021 (the engine's 502 `loader_closed`), against the made-up
// engine (fixtures/engine.ts): Connection and the setup steps say how to start the ELF loader, and
// "Start the ELF loader with GoldHEN" sends it to 9090, then the helper to 9021. No engine runs and
// no PS4 is contacted.
import { expect, test, type Request } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const CLOSED = { status: 502, body: { error: `connect ${TEST_PS4.addr}:9021: Connection refused`, reason: "loader_closed" } };
const ELFLDR = {
  id: "elfldr",
  name: "elfldr",
  host: "github.com",
  owner: "ps4-payload-dev",
  repo: "elfldr",
  current: { tag: "v0.7", file: "elfldr.elf", path: "/data/payloads/elfldr/v0.7/elfldr.elf", size: 40960, downloaded_at: 1767225600 },
  versions: [],
};
const portOf = (req: Request) => new URL(req.url()).searchParams.get("port");

test("Connection: nothing on 9021 starts the ELF loader through GoldHEN, then sends the helper", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  const helperPorts: (string | null)[] = [];
  let loaderSend: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/status") return { body: { ok: false } };
    if (path === "/api/payload/send") {
      helperPorts.push(portOf(req));
      // The first send finds nothing; after the ELF loader went to 9090 the helper goes through.
      return loaderSend ? { body: { ok: true, bytes: 1, helper: true } } : CLOSED;
    }
    if (path === "/api/payloads/sources") return { body: { sources: [] } };
    if (path === "/api/payloads/sources/elfldr/download") return { body: ELFLDR };
    if (path === "/api/ps4/payloads/send") {
      loaderSend = bodyOf(req);
      return { body: { ok: true, bytes: 40960, port: 9090, helper: false } };
    }
    return undefined;
  });
  await openScreen(page, "/connection", "Connection");
  await page.getByRole("button", { name: "Send helper" }).click();
  const card = page.getByTestId("loader-closed");
  await expect(card).toContainText("Nothing answered on port 9021, the ELF loader. With GoldHEN, start the ELF loader first:");
  await expect(card.getByText("nexHEN starts the ELF loader on 9021 by itself.")).toBeVisible();
  await expect(card.getByRole("link", { name: "Help" })).toHaveAttribute("href", /faq\?item=loader/);
  await card.getByRole("button", { name: "Start the ELF loader with GoldHEN" }).click();
  await expect(page.getByText("Helper sent", { exact: false })).toBeVisible({ timeout: 15000 });
  expect(loaderSend).toMatchObject({ addr: TEST_PS4.addr, path: ELFLDR.current.path, port: 9090 });
  expect(helperPorts).toEqual(["9021", "9021"]);
  await expect(card).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("Connection: or the helper goes to GoldHEN's 9090", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  const helperPorts: (string | null)[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/status") return { body: { ok: false } };
    if (path === "/api/payload/send") {
      helperPorts.push(portOf(req));
      return portOf(req) === "9090" ? { body: { ok: true, bytes: 1, helper: true } } : CLOSED;
    }
    return undefined;
  });
  await openScreen(page, "/connection", "Connection");
  await page.getByRole("button", { name: "Send helper" }).click();
  await page.getByTestId("loader-closed").getByRole("button", { name: /^Or send the helper to 9090/ }).click();
  await expect(page.getByText("Helper sent", { exact: false })).toBeVisible();
  expect(helperPorts).toEqual(["9021", "9090"]);
  expect(errors).toEqual([]);
});

// #188: an update, so an older helper answers, and only GoldHEN's 9090 is open.
for (const where of ["the update banner", "Connection"] as const) {
  test(`An older helper runs: ${where} offers the loader help, and 9090 takes the update`, async ({ page }) => {
    const { errors, allow } = watchErrors(page);
    allow(/status of 502/);
    await seedConsole(page);
    const helperPorts: (string | null)[] = [];
    await mockEngine(page, (path, req) => {
      if (path === "/api/version") return { body: { name: "ps4upload-engine", version: "0.0.35" } };
      if (path === "/api/ps4/status") return { body: { ok: true, version: "0.0.33", paired: true, firmware: "14.00" } };
      if (path === "/api/payload/send") {
        helperPorts.push(portOf(req));
        return portOf(req) === "9090" ? { body: { ok: true, bytes: 1, helper: true } } : CLOSED;
      }
      return undefined;
    });
    if (where === "Connection") {
      await openScreen(page, "/connection", "Connection");
      await page.getByRole("button", { name: "Send helper" }).click();
    } else {
      await openScreen(page, "/files", "Files");
      await page.getByTestId("helper-update-now").click();
    }
    await page.getByTestId("loader-closed").getByRole("button", { name: /^Or send the helper to 9090/ }).click();
    await expect(page.getByTestId("loader-closed")).toHaveCount(0);
    await expect(page.getByText("Helper sent", { exact: false }).first()).toBeVisible();
    expect(helperPorts).toEqual(["9021", "9090"]);
    expect(errors).toEqual([]);
  });
}

test("Setup: the loader step says what to do with GoldHEN only, and a closed 9021 shows the card", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/status") return { body: { ok: false } };
    if (path === "/api/payload/send") return CLOSED;
    return undefined;
  });
  await openScreen(page, "/first-run", "Set up a PS4");
  await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await page.getByLabel("The PS4 is jailbroken and GoldHEN is running").check();
  await expect(page.getByTestId("firstrun-loader-goldhen")).toContainText("Only GoldHEN's loader on 9090?");
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByTestId("loader-closed")).toBeVisible();
  await expect(page.getByTestId("loader-closed").getByRole("button", { name: "Start the ELF loader with GoldHEN" })).toBeEnabled();
  expect(errors).toEqual([]);
});
