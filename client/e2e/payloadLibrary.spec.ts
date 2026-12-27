// Payloads › Library against a made-up engine (no internet, no PS4): download, send, update, a
// chosen pre-release, going back a version, and deleting a download, on a computer and a phone.
// PS4UPLOAD_SHOTS=<dir> also saves screenshots.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

const SHOTS = process.env.PS4UPLOAD_SHOTS;

const entry = (id: string, name: string, asset_hint: string) => ({
  id,
  name,
  role: "",
  homepage: `https://github.com/someone/${id}`,
  releases_url: `https://github.com/someone/${id}/releases`,
  asset_hint,
});
const CATALOG = [
  entry("nexhen", "nexHEN", "nexhen-ps4.elf"),
  entry("goldhen", "GoldHEN", ""),
  entry("elfldr", "elfldr", "elfldr.elf"),
  entry("ftpsrv", "ftpsrv", "ftpsrv-ps4.elf"),
  entry("klogsrv", "klogsrv", "klogsrv-ps4.elf"),
  entry("nanodns", "nanoDNS", "nanodns-ps4.elf"),
  entry("np-fake-signin", "np-fake-signin", "np-fake-signin-ps4"),
];
const copy = (id: string, tag: string) => ({
  tag,
  file: `${id}-ps4.elf`,
  path: `/data/payloads/${id}/${tag}/${id}-ps4.elf`,
  size: 90000,
  downloaded_at: 1,
  sha256: "ab".repeat(32),
});
const source = (id: string, current: string, kept: string[]) => ({
  id,
  name: id,
  host: "github.com",
  owner: "someone",
  repo: id,
  asset_hint: "ps4",
  releases_url: `https://github.com/someone/${id}/releases`,
  current: copy(id, current),
  versions: kept.map((t) => copy(id, t)),
});

async function open(page: Page) {
  const calls: string[] = [];
  let sources = [source("ftpsrv", "v0.22", ["v0.22", "v0.21"]), source("me-tool", "v1", ["v1"])];
  await mockEngine(page, (path, req) => {
    if (path === "/api/payloads/catalog") return { body: { payloads: CATALOG } };
    if (path === "/api/payloads/sources") return { body: { sources } };
    const ftp = sources.find((s) => s.id === "ftpsrv");
    const updates = ftp
      ? [{ id: "ftpsrv", name: "ftpsrv", current: ftp.current.tag, latest: "v0.23", newer: !ftp.versions.some((v) => v.tag === "v0.23") }]
      : [];
    if (path === "/api/payloads/updates" || path === "/api/payloads/updates/check")
      return { body: { checked_at: 1767225600, updates } };
    const at = /^\/api\/payloads\/sources\/([^/]+)(?:\/(releases|download|rollback))?$/.exec(path);
    if (at) {
      const [, id, what] = at;
      if (what === "releases")
        return {
          body: {
            releases: (id === "me-tool" ? ["v1"] : ["v0.5-test1", "v0.4", "v0.3", "v0.2", "v0.1", "v0.0.9"]).map((tag, i) => ({
              tag,
              prerelease: i === 0,
              published_at: `2026-0${8 - i}-04T00:00:00Z`,
              files: [
                { name: `${id}-ps4.elf`, size: 129_000 },
                // One project has a second build, for other firmwares.
                ...(id === "me-tool" ? [{ name: `${id}-ps4-12xx.elf`, size: 129_000 }] : []),
              ],
            })),
          },
        };
      calls.push(`${what ?? req.method()} ${id} ${req.postData() ?? ""}`.trim());
      if (!what) {
        sources = sources.filter((s) => s.id !== id);
        return { body: { ok: true } };
      }
      // Its site gives the file to web browsers only.
      if (id === "np-fake-signin" || id === "klogsrv")
        return { status: 502, body: { error: "HTTP 403", reason: "browser_only" } };
      const tag = (bodyOf(req).tag as string | undefined) ?? "v0.23";
      const kept = sources.find((s) => s.id === id)?.versions.map((v) => v.tag) ?? [];
      const next = source(id, tag, what === "download" ? [tag, ...kept.filter((t) => t !== tag)] : kept);
      sources = [...sources.filter((s) => s.id !== id), next];
      return { body: next };
    }
    if (path === "/api/ps4/payloads/send") {
      calls.push(`send ${String(bodyOf(req).path)} ${String(bodyOf(req).port)}`);
      return { body: { ok: true, bytes: 90000, port: bodyOf(req).port } };
    }
    return undefined;
  });
  await page.goto("/#/payloads?tab=library");
  await expect(row(page, "ftpsrv")).toBeVisible();
  return calls;
}
const row = (page: Page, id: string) => page.getByTestId(`payload-row-${id}`);

for (const [name, size] of [
  ["desktop", { width: 1280, height: 900 }],
  ["phone", { width: 390, height: 844 }],
] as const) {
  test.describe(name, () => {
    test.use({ viewport: size });

    test("downloads, updates, sends and goes back", async ({ page }) => {
      const { errors } = watchErrors(page);
      await seedConsole(page);
      const calls = await open(page);
      await expect(page.getByRole("tab")).toHaveText([/Library/, /On the PS4/, /Send payload/]);
      expect(await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)).toBeLessThanOrEqual(0);

      if (SHOTS) await page.screenshot({ path: `${SHOTS}/library-${name}.png` });

      // Nothing is sent or downloaded by opening it.
      expect(calls).toEqual([]);

      // A first download, then it can be sent.
      await expect(row(page, "nanodns").getByRole("button", { name: /^Send/ })).toHaveCount(0);
      await row(page, "nanodns").getByRole("button", { name: "Download nanoDNS" }).click();
      await expect(row(page, "nanodns").getByText("Downloaded nanoDNS v0.23")).toBeVisible();
      expect(calls).toEqual(["download nanodns {}"]);
      await row(page, "nanodns").getByRole("button", { name: "Send nanoDNS to the PS4" }).click();
      await expect(row(page, "nanodns").getByText(/^Sent .* to port 9021/)).toBeVisible();
      expect(calls[1]).toBe("send /data/payloads/nanodns/v0.23/nanodns-ps4.elf 9021");

      // An update, then back to the version before it.
      await row(page, "ftpsrv").getByRole("button", { name: "Update to v0.23" }).click();
      await expect(row(page, "ftpsrv").getByText("v0.23", { exact: true })).toBeVisible();
      await expect(row(page, "ftpsrv").getByRole("button", { name: /^Update to/ })).toHaveCount(0);
      await row(page, "ftpsrv").getByRole("button", { name: "More for ftpsrv" }).click();
      await page.getByRole("menuitem", { name: "Roll back to v0.22" }).click();
      await expect(row(page, "ftpsrv").getByText("v0.22", { exact: true })).toBeVisible();
      expect(calls).toContain('rollback ftpsrv {"tag":"v0.22"}');

      // Every version, the pre-release too.
      await row(page, "elfldr").getByRole("button", { name: /elfldr/ }).first().click();
      const versions = page.getByTestId("payload-versions-elfldr");
      await expect(versions.getByText("Pre-release")).toHaveCount(1);
      await expect(versions.getByRole("button", { name: "Download" })).toHaveCount(5);
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/versions-${name}.png` });
      await versions.getByRole("button", { name: "Show all 6" }).click();
      await versions.getByRole("button", { name: "Download" }).first().click();
      await expect.poll(() => calls).toContain('download elfldr {"tag":"v0.5-test1","file":"elfldr-ps4.elf"}');

      // The copies on this computer go when asked.
      await row(page, "ftpsrv").getByRole("button", { name: "More for ftpsrv" }).click();
      await page.getByRole("menuitem", { name: "Delete from this computer" }).click();
      await page.getByRole("alertdialog").getByRole("button", { name: "Remove" }).click();
      await expect(row(page, "ftpsrv").getByRole("button", { name: "Download ftpsrv" })).toBeVisible();
      expect(errors).toEqual([]);
    });
  });
}

test("a file of the user's own source is named before it is sent, and 9090 is warned about", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(
    (addr) => window.localStorage.setItem("ps4upload.payloads.v1", JSON.stringify({ recent: [], ports: { [addr]: 9090 } })),
    TEST_PS4.addr,
  );
  const calls = await open(page);
  await expect(page.getByText("every payload runs inside one shared process", { exact: false })).toBeVisible();
  const mine = page.getByTestId("payload-sources").getByTestId("payload-row-me-tool");
  await mine.getByRole("button", { name: "Send me-tool to the PS4" }).click();
  const ask = page.getByRole("dialog").or(page.getByRole("alertdialog"));
  await expect(ask.getByText(`SHA-256: ${"ab".repeat(32)}`)).toBeVisible();
  expect(calls).toEqual([]);
  await ask.getByRole("button", { name: "Send", exact: true }).click();
  await expect.poll(() => calls).toEqual(["send /data/payloads/me-tool/v1/me-tool-ps4.elf 9090"]);
  expect(errors).toEqual([]);
});

test("GoldHEN is a page only, the sign-in goes by way of Users, and nothing is sent without a PS4", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/502/);
  const calls = await open(page);
  await expect(row(page, "goldhen").getByRole("button", { name: "Project page" })).toBeVisible();
  await expect(row(page, "goldhen").getByRole("button", { name: /Download/ })).toHaveCount(0);
  await row(page, "ftpsrv").getByRole("button", { name: "Send ftpsrv to the PS4" }).click();
  await expect(row(page, "ftpsrv").getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(calls).toEqual([]);

  // A file its site gives to web browsers only: its page, then the file picked by hand.
  await row(page, "klogsrv").getByRole("button", { name: "Download klogsrv" }).click();
  await expect(row(page, "klogsrv").getByText("has to be downloaded in a web browser", { exact: false })).toBeVisible();
  await expect(row(page, "klogsrv").getByRole("button", { name: "Open the release page" })).toBeVisible();
  await expect(row(page, "klogsrv").getByRole("button", { name: "Accounts", exact: true })).toHaveCount(0);
  await row(page, "np-fake-signin").getByRole("button", { name: "Download np-fake-signin" }).click();
  await row(page, "np-fake-signin").getByRole("button", { name: "Accounts", exact: true }).click();
  await expect(page).toHaveURL(/\/accounts/);
  expect(errors).toEqual([]);
});

test("a release with several builds says which one is on this computer", async ({ page }) => {
  const { errors } = watchErrors(page);
  await open(page);
  await row(page, "me-tool").getByRole("button", { name: /me-tool/ }).first().click();
  const versions = page.getByTestId("payload-versions-me-tool");
  await expect(versions.getByText("On this computer")).toContainText("me-tool-ps4.elf");
  await expect(versions.getByRole("button", { name: "me-tool-ps4-12xx.elf" })).toBeVisible();
  await expect(versions.getByRole("button", { name: "me-tool-ps4.elf", exact: true })).toHaveCount(0);
  expect(errors).toEqual([]);
});
