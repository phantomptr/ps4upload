// Hardware, and Connection's Health Check tab, in a real browser against the made-up engine
// (fixtures/engine.ts): the health check's warnings and what to do about each, a PS4 that reports
// no temperatures, and a helper that is not running. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("Hardware asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/hardware", "Hardware");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a helper that isn't running: the health check says to send it, and Open leads to Home", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/status" ? { body: { ok: false } } : undefined));
  await openScreen(page, "/connection?tab=health", "Health Check");
  await expect(page.getByText("The helper is not running on this PS4.")).toBeVisible();
  await expect(page.getByText("Send the helper from Home.")).toBeVisible();
  await page.getByRole("main").getByRole("link", { name: "Open", exact: true }).first().click();
  await expect(page.getByRole("heading", { level: 1, name: "Home", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Hardware waits for the helper, and leads to the health check", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/status" ? { body: { ok: false } } : undefined));
  await openScreen(page, "/hardware", "Hardware");
  await expect(page.getByText("Shown once the helper answers.").first()).toBeVisible();
  await expect(page.getByText("The health check and the network check are on Connection:")).toBeVisible();
  await page.getByRole("main").getByRole("link", { name: "Health Check", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Health Check", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("low space, no GoldHEN folder and an older helper are each a warning with what to do", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 404/);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/status") return { body: { ok: true, firmware: "9.00", model: "CUH-7215B", version: "0.0.1", paired: true } };
    if (path === "/api/version") return { body: { version: "0.0.9" } };
    if (path === "/api/ps4/volumes")
      return { body: { ok: true, volumes: [{ path: "/user", fs: "ufs", total: 862e9, free: 5e9, writable: true }] } };
    if (path === "/api/ps4/fs/stat") return { status: 404, body: { error: "no such file", reason: "not_found" } };
    return undefined;
  });
  await openScreen(page, "/connection?tab=health", "Health Check");
  await expect(page.getByText("The internal storage has less than 10 GiB free.", { exact: false })).toBeVisible();
  await expect(page.getByText("There is no /data/GoldHEN folder on this PS4.")).toBeVisible();
  await expect(page.getByText("Cheats and patches need GoldHEN.", { exact: false })).toBeVisible();
  await expect(page.getByText("The helper is older (0.0.1) than this app (0.0.9).")).toBeVisible();
  await expect(page.getByText("Send the helper again to update it.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a loader port saved on Payloads shows in the health check", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript((addr) => {
    window.localStorage.setItem("ps4upload.payloads.v1", JSON.stringify({ recent: [], ports: { [addr]: 9090 } }));
  }, TEST_PS4.addr);
  await mockEngine(page);
  await openScreen(page, "/connection?tab=health", "Health Check");
  await expect(page.getByText("Saved for this PS4: port 9090.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a PS4 that reports no temperatures says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/temps" ? { body: { ok: true, cpu: null, soc: null } } : undefined));
  await openScreen(page, "/hardware", "Hardware");
  await expect(page.getByText("No temperatures")).toBeVisible();
  expect(errors).toEqual([]);
});

test("Check again asks the PS4 again", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/connection?tab=health", "Health Check");
  await expect(page.getByText("GoldHEN's folder is there (/data/GoldHEN).")).toBeVisible();
  const before = asked.filter((p) => p === "/api/ps4/fs/stat").length;
  await page.getByRole("button", { name: "Check again" }).click();
  await expect.poll(() => asked.filter((p) => p === "/api/ps4/fs/stat").length).toBeGreaterThan(before);
  expect(errors).toEqual([]);
});
