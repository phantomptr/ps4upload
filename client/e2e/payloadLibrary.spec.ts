// Payload catalog and sources on the Payloads screen, against a made-up engine (no internet, no PS4).
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const SOURCE = {
  id: "ftpsrv",
  name: "ftpsrv",
  host: "github.com",
  owner: "ps5-payload-dev",
  repo: "ftpsrv",
  asset_hint: "ftpsrv-ps4.elf",
  releases_url: "https://github.com/ps5-payload-dev/ftpsrv/releases",
  current: { tag: "v0.22", file: "ftpsrv-ps4.elf", path: "/data/payloads/ftpsrv/v0.22/ftpsrv-ps4.elf", size: 90000, downloaded_at: 1 },
  versions: [
    { tag: "v0.22", file: "ftpsrv-ps4.elf", path: "/data/payloads/ftpsrv/v0.22/ftpsrv-ps4.elf", size: 90000, downloaded_at: 1 },
    { tag: "v0.21", file: "ftpsrv-ps4.elf", path: "/data/payloads/ftpsrv/v0.21/ftpsrv-ps4.elf", size: 89000, downloaded_at: 0 },
  ],
};

test("a catalog payload is added, updated, sent and rolled back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let added = false;
  let sent: unknown = null;
  let rolled = false;
  await mockEngine(page, (path, req) => {
    if (path === "/api/payloads/catalog")
      return {
        body: {
          payloads: [
            { id: "goldhen", name: "GoldHEN", role: "", homepage: "https://github.com/GoldHEN/GoldHEN", releases_url: "https://github.com/GoldHEN/GoldHEN/releases", asset_hint: "" },
            { id: "ftpsrv", name: "ftpsrv", role: "", homepage: "https://github.com/ps5-payload-dev/ftpsrv", releases_url: SOURCE.releases_url, asset_hint: "ftpsrv-ps4.elf" },
          ],
        },
      };
    if (path === "/api/payloads/sources" && req.method() === "POST") {
      added = true;
      return { body: SOURCE };
    }
    if (path === "/api/payloads/sources") return { body: { sources: added ? [SOURCE] : [] } };
    if (path === "/api/payloads/updates") return { body: { checked_at: null, updates: [] } };
    if (path === "/api/payloads/updates/check")
      return { body: { checked_at: 1767225600, updates: [{ id: "ftpsrv", name: "ftpsrv", current: "v0.22", latest: "v0.23", newer: true }] } };
    if (path === "/api/payloads/sources/ftpsrv/rollback") {
      rolled = true;
      return { body: SOURCE };
    }
    if (path === "/api/ps4/payloads/send") {
      sent = JSON.parse(req.postData() ?? "{}");
      return { body: { ok: true, bytes: 90000, port: 9021 } };
    }
    return undefined;
  });
  await openScreen(page, "/payloads", "Payloads");
  await page.getByRole("tab", { name: "Library" }).click();
  await expect(page.getByText("Set up from its page")).toBeVisible();
  await page.getByRole("button", { name: "Add ftpsrv as a source" }).click();
  await page.getByRole("tab", { name: "Sources & updates" }).click();
  await expect(page.getByText("Version v0.22 on this computer", { exact: false })).toBeVisible();

  await page.getByRole("button", { name: "Check for updates" }).click();
  await expect(page.getByText("v0.23 is out")).toBeVisible();

  await page.getByRole("button", { name: "Send ftpsrv to the PS4" }).click();
  await expect.poll(() => sent).toMatchObject({ path: SOURCE.current.path, port: 9021 });

  await page.getByRole("button", { name: "Back to v0.21" }).click();
  await expect.poll(() => rolled).toBe(true);
  expect(errors).toEqual([]);
});
