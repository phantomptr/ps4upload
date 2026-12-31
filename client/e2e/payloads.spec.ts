// Payloads in a real browser, against the made-up engine (fixtures/engine.ts): the loader port,
// the recent list, what runs on the PS4, the payload sources, and sending from the web page (a file
// picked there, or one named by its path on the engine's computer). No engine runs and no PS4 is
// contacted.
import { expect, test, type Page } from "@playwright/test";
import {
  FAILED_500,
  INTERNAL,
  INTERNAL_TEXT,
  TEST_PS4,
  bodyOf,
  mockEngine,
  openScreen,
  seedConsole,
  watchErrors,
} from "./fixtures/engine";

const stored = (page: Page) =>
  page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.payloads.v1") ?? "{}") as { ports?: Record<string, number> });

async function openSend(page: Page) {
  await openScreen(page, "/payloads", "Payloads");
  await page.getByRole("tab", { name: "Send payload" }).click();
}

const SOURCE = {
  id: "ftpsrv",
  name: "ftpsrv",
  host: "github.com",
  owner: "example",
  repo: "ftpsrv",
  asset_hint: "ps4.elf",
  releases_url: "https://github.com/example/ftpsrv/releases",
  current: null,
  versions: [],
};

test("without a PS4 Payloads opens on the library, and the other tabs ask for one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/payloads", "Payloads");
  await expect(page.getByRole("tab", { name: "Library" })).toHaveAttribute("aria-selected", "true");
  await page.getByRole("tab", { name: "Send payload" }).click();
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("Send warns before sending, and takes a file from this device", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openSend(page);
  await expect(page.getByRole("tab", { name: "Send payload" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("Send only files you trust: a payload runs with full access to the PS4.")).toBeVisible();
  await expect(page.getByTestId("browser-pick").getByRole("button", { name: "Choose files" })).toBeVisible();
  await expect(page.getByText("On port 9090 (GoldHEN's own loader) every payload runs inside one shared process", { exact: false })).toBeVisible();
  await expect(page.getByText("Nothing sent yet.", { exact: false })).toBeVisible();
  await expect(page.getByRole("button", { name: "Choose a payload and send it" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the loader port is kept for this PS4, and a wrong one is refused", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openSend(page);
  await expect(page.getByRole("radio", { name: /^9021: ELF loader/ })).toBeChecked();
  await page.getByRole("radio", { name: /^9090: GoldHEN/ }).check();
  await expect(page.getByText("The port is saved for this PS4.")).toBeVisible();
  await expect.poll(async () => (await stored(page)).ports?.[TEST_PS4.addr]).toBe(9090);

  await page.getByRole("radio", { name: "Another port" }).check();
  const number = page.getByRole("textbox", { name: "Port number" });
  await number.fill("0");
  await expect(page.getByText("Enter a port from 1 to 65535.")).toBeVisible();
  await number.fill("9025");
  await number.press("Enter");
  await expect(page.getByText("The port is saved for this PS4.")).toBeVisible();
  await expect.poll(async () => (await stored(page)).ports?.[TEST_PS4.addr]).toBe(9025);
  await page.reload();
  await expect(page.getByRole("radio", { name: "Another port" })).toBeChecked();
  await expect(page.getByRole("textbox", { name: "Port number" })).toHaveValue("9025");
  expect(errors).toEqual([]);
});

test("the recent list says how each send went, and a file can be removed from it", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => {
    window.localStorage.setItem(
      "ps4upload.payloads.v1",
      JSON.stringify({
        recent: [
          { path: "/p/ftp.elf", lastSent: 2, port: 9021, ok: true, bytes: 2048 },
          { path: "/p/bad.elf", lastSent: 1, port: 9021, ok: false, error: "Nothing answered" },
        ],
        ports: {},
      }),
    );
  });
  await mockEngine(page);
  await openSend(page);
  await expect(page.getByText("/p/ftp.elf", { exact: true })).toBeVisible();
  await expect(page.getByText(/^Sent .* to port 9021 \(/)).toBeVisible();
  await expect(page.getByText(/on port 9021: Nothing answered/)).toBeVisible();
  await page.getByRole("button", { name: "Remove from the list" }).last().click();
  await expect(page.getByText("/p/bad.elf", { exact: true })).toHaveCount(0);
  await expect(page.getByText("/p/ftp.elf", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("On the PS4 lists what runs, and every process where the Running tab's address points", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) =>
    path === "/api/ps4/process/list"
      ? {
          body: {
            ok: true,
            procs: [
              { pid: 80, name: "eboot.bin", title_id: "CUSA07211", memory_mib: 812, threads: 40, kind: "app", is_self: false, protected: null },
              { pid: 90, name: "ftpsrv.elf", title_id: "", memory_mib: 4, threads: 2, kind: "payload", is_self: false, protected: null },
              { pid: 99, name: "ps4upload.elf", title_id: "", memory_mib: 140, threads: 12, kind: "payload", is_self: true, protected: "helper" },
            ],
            self: 99,
            truncated: false,
          },
        }
      : undefined,
  );
  await openScreen(page, "/payloads", "Payloads");
  await expect(page.getByRole("tab", { name: "On the PS4" })).toHaveAttribute("aria-selected", "true");
  const running = page.getByTestId("payloads-running");
  await expect(running.getByText("ftpsrv.elf", { exact: true })).toBeVisible();
  await expect(running.getByText("The helper itself")).toBeVisible();
  await expect(running.getByText("eboot.bin")).toHaveCount(0);
  // The helper is never stopped from here.
  await expect(running.getByRole("button", { name: /^Stop/ })).toHaveCount(1);
  await running.getByRole("button", { name: "Stop ftpsrv.elf" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Stop" }).click();
  await expect.poll(() => asked.includes("/api/ps4/process/kill")).toBe(true);

  await page.goto("/#/payloads?tab=running");
  await expect(page.getByRole("tab", { name: "On the PS4" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByTestId("payloads-processes").getByText("eboot.bin", { exact: true })).toBeVisible();
  await page.getByRole("tab", { name: "Library" }).click();
  await expect(page).toHaveURL(/tab=catalog$/);
  expect(errors).toEqual([]);
});

test("a source is added by its link and removed after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let added: Record<string, unknown> | null = null;
  let removed = false;
  await mockEngine(page, (path, req) => {
    if (path === "/api/payloads/sources" && req.method() === "POST") {
      added = bodyOf(req);
      return { body: SOURCE };
    }
    if (path === "/api/payloads/sources") return { body: { sources: added && !removed ? [SOURCE] : [] } };
    if (path === "/api/payloads/sources/ftpsrv" && req.method() === "DELETE") {
      removed = true;
      return { body: { ok: true } };
    }
    if (path === "/api/payloads/updates") return { body: { checked_at: null, updates: [] } };
    return undefined;
  });
  await page.goto("/#/payloads?tab=sources");
  await expect(page.getByRole("tab", { name: "Library" })).toHaveAttribute("aria-selected", "true");
  await page.getByRole("textbox", { name: "Add a repository by its link" }).fill(SOURCE.releases_url);
  await page.getByRole("textbox", { name: "Part of the file name (optional)" }).fill("ps4.elf");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  const row = page.getByTestId("payload-sources").getByTestId("payload-row-ftpsrv");
  await expect(row.getByRole("button", { name: "Download ftpsrv" })).toBeVisible();
  expect(added).toMatchObject({ url: SOURCE.releases_url, asset_hint: "ps4.elf" });
  await row.getByRole("button", { name: "More for ftpsrv" }).click();
  await page.getByRole("menuitem", { name: "Remove" }).click();
  const ask = page.getByRole("alertdialog", { name: "Remove ftpsrv?" });
  await ask.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(row).toHaveCount(0);
  expect(removed).toBe(true);
  expect(errors).toEqual([]);
});

test("a library that could not load is shown in plain words and retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => {
    if (path === "/api/payloads/catalog" && fail) return INTERNAL;
    if (path === "/api/payloads/catalog")
      return { body: { payloads: [{ id: "goldhen", name: "GoldHEN", role: "", homepage: "https://example.org", releases_url: "https://example.org/r", asset_hint: "" }] } };
    if (path === "/api/payloads/sources") return { body: { sources: [] } };
    if (path === "/api/payloads/updates") return { body: { checked_at: null, updates: [] } };
    return undefined;
  });
  await page.goto("/#/payloads?tab=library");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(page.getByText("GoldHEN", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("the web page sends a picked payload, and keeps one named by its path for playlists", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const sent: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/upload/stage") return { body: { upload_id: "u1", files: [{ path: "/data/uploads/u1/ftp.elf" }], root: null } };
    if (path === "/api/ps4/payloads/send") {
      sent.push(bodyOf(req).path);
      return { body: { ok: true, bytes: 2048, port: 9021 } };
    }
    return undefined;
  });
  await page.addInitScript(() => {
    window.localStorage.setItem("ps4upload.payloads.playlist.v1", JSON.stringify({ paths: ["/srv/one.elf", "/srv/two.elf"], gap: 3 }));
  });
  await openSend(page);
  await page.getByTestId("browser-pick").locator("input[type=file]").setInputFiles({ name: "ftp.elf", mimeType: "application/octet-stream", buffer: Buffer.from("x") });
  await expect(page.getByText("to port 9021. Wait for the payload", { exact: false })).toBeVisible();
  expect(sent).toEqual(["/data/uploads/u1/ftp.elf"]);
  // The engine's copy of a picked file does not last, so it is not kept to send again.
  await expect(page.getByText("/data/uploads/u1/ftp.elf", { exact: true })).toHaveCount(0);

  const byPath = page.getByRole("textbox", { name: "Or type a path on the engine's computer" });
  for (const p of ["/srv/one.elf", "/srv/two.elf"]) {
    await byPath.fill(p);
    await byPath.press("Enter");
    await expect(page.getByText(p, { exact: true })).toBeVisible();
  }
  sent.length = 0;
  // The one playlist of before is the first of the list now.
  await page.getByTestId("playlist").getByRole("button", { name: "Run", exact: true }).click();
  await expect.poll(() => sent, { timeout: 10_000 }).toEqual(["/srv/one.elf", "/srv/two.elf"]);
  expect(errors).toEqual([]);
});

test("a playlist left running is in Activity with a Stop, and stopping it there sends no more", async ({ page }) => {
  const { errors } = watchErrors(page);
  await page.clock.install();
  await seedConsole(page);
  const sent: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/payloads/send") {
      sent.push(bodyOf(req).path);
      return { body: { ok: true, bytes: 2048, port: 9021 } };
    }
    return undefined;
  });
  await page.addInitScript(() => {
    window.localStorage.setItem(
      "ps4upload.payloads.v1",
      JSON.stringify({
        recent: [
          { path: "/srv/one.elf", lastSent: 2, port: 9021, ok: true, bytes: 2048 },
          { path: "/srv/two.elf", lastSent: 1, port: 9021, ok: true, bytes: 2048 },
        ],
        ports: {},
      }),
    );
    window.localStorage.setItem("ps4upload.payloads.playlist.v1", JSON.stringify({ paths: ["/srv/one.elf", "/srv/two.elf"], gap: 300 }));
  });
  await openSend(page);
  await page.getByTestId("playlist").getByRole("button", { name: "Run", exact: true }).click();
  await expect.poll(() => sent).toEqual(["/srv/one.elf"]);
  // Leave the screen during the wait before the second payload: a long one, so that a busy computer
  // gets to Stop in it.
  await page.goto("/#/activity");
  const stop = page.getByRole("button", { name: "Stop New playlist" });
  await expect(stop).toBeVisible();
  await stop.click();
  await expect(stop).toHaveCount(0);
  // Past that wait: the second payload was never sent.
  await page.clock.fastForward(301_000);
  await page.waitForTimeout(300);
  expect(sent).toEqual(["/srv/one.elf"]);
  // Back on Payloads the playlist is ready to be sent again, not shown as still running.
  await openSend(page);
  await expect(page.getByTestId("playlist").getByRole("button", { name: "Run", exact: true })).toBeEnabled();
  expect(errors).toEqual([]);
});
