// Adding a place without knowing its protocol, in a real browser against a made-up engine: no
// engine runs, no server is contacted.
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

interface Form {
  source: { protocol: string; host: string; port?: number; share?: string; user?: string; start_path?: string; name?: string };
  password?: string;
  host_key?: string;
}

const AWAY: Answer = { body: { ok: false, error: "Can't reach 192.0.2.20:445: timed out", reason: "source_unreachable" } };
const OK: Answer = { body: { ok: true } };
const services = ["gdrive", "onedrive", "baidu", "dropbox"].map((id) => ({
  id,
  name: id,
  available: id !== "dropbox",
  key: "id_and_secret",
  sign_in: "browser",
  app_folder: id === "baidu",
}));

/** The screen with a NAS that answers `test` and `shares` as told. */
async function open(page: Page, o: { test?: (f: Form) => Answer | undefined; shares?: (f: Form) => Answer; lang?: string } = {}) {
  await seedConsole(page);
  if (o.lang) await page.addInitScript((l) => window.localStorage.setItem("ps4upload.lang", l), o.lang);
  const tried: string[] = [];
  let saved: Form | null = null;
  await mockEngine(page, (path, req) => {
    const form = () => JSON.parse(req.postData() ?? "{}") as Form;
    if (path === "/api/sources/cloud") return { body: { services } };
    if (path === "/api/sources/test") {
      tried.push(form().source.protocol);
      return o.test?.(form()) ?? AWAY;
    }
    if (path === "/api/sources/shares") {
      tried.push("shares");
      return o.shares?.(form()) ?? { status: 502, body: { error: "Can't reach 192.0.2.20:445", reason: "source_unreachable" } };
    }
    if (path === "/api/sources" && req.method() === "POST") {
      saved = form();
      return { body: { id: "new-1a2b", has_secret: true, ...saved.source } };
    }
    if (path === "/api/sources") return { body: { sources: saved ? [{ id: "new-1a2b", has_secret: true, ...saved.source }] : [] } };
    if (path === "/api/sources/browse") return { body: { entries: [{ name: "PS4 games", is_dir: true, size: 0, mtime: null }], next_cursor: null } };
    if (/\/test$/.test(path)) return OK;
    return undefined;
  });
  if (o.lang) await page.goto("/#/shared-folders");
  else await openScreen(page, "/shared-folders", "Shared Folders");
  await expect(page.locator("#servers-heading")).toBeVisible();
  return { tried, saved: () => saved };
}

const add = (page: Page) => page.locator("section[aria-labelledby=servers-heading] button").nth(1).click();

async function shot(page: Page, name: string) {
  if (!process.env.SHOTS) return;
  await page.waitForTimeout(250);
  await page.screenshot({ path: `${process.env.SHOTS}/${name}.png` });
}

const box = (page: Page, id: string) => page.getByTestId(`place-${id}`);

test("a NAS by its brand: Connect finds SMB, asks which folder, saves it and opens it", async ({ page }) => {
  const { errors } = watchErrors(page);
  const { tried, saved } = await open(page, {
    shares: () => ({ body: { shares: [{ name: "Media", comment: "" }, { name: "Games", comment: "" }, { name: "Backup", comment: "" }] } }),
    test: (f) => (f.source.protocol === "smb" && f.source.share === "Games" ? OK : undefined),
  });
  await add(page);
  await shot(page, "1-places");
  await box(page, "synology").click();
  await expect(box(page, "connect")).toBeDisabled();
  await box(page, "address").fill("192.0.2.20");
  await box(page, "user").fill("me");
  await box(page, "password").fill("hunter2");
  await shot(page, "2-synology");
  await box(page, "connect").click();
  // In a window this low the answer is below the fields: it comes into view by itself.
  await expect(box(page, "shares")).toBeInViewport({ ratio: 0.9 });
  await shot(page, "3-shares");
  await box(page, "shares").getByRole("button", { name: "Games" }).click();
  await expect(page.getByText("Synology is connected with SMB.")).toBeVisible();
  await expect(page.getByText("PS4 games")).toBeVisible();
  await shot(page, "4-connected");
  expect(tried).toEqual(["shares", "smb"]);
  expect(saved()).toMatchObject({ source: { name: "Synology", protocol: "smb", host: "192.0.2.20", share: "Games", user: "me" }, password: "hunter2" });
  expect(errors).toEqual([]);
});

test("a refused password goes to one protocol, once, and not again until it is changed", async ({ page }) => {
  const { tried } = await open(page, { shares: () => ({ status: 502, body: { error: "Sign-in failed: STATUS_LOGON_FAILURE", reason: "source_auth" } }) });
  await add(page);
  await box(page, "windows").click();
  await box(page, "address").fill("192.0.2.20");
  await box(page, "user").fill("me");
  await box(page, "password").fill("wrong");
  await box(page, "connect").click();
  await expect(box(page, "auth")).toContainText("Nothing else was tried");
  await shot(page, "5-refused");
  await expect(box(page, "connect")).toBeDisabled();
  expect(tried).toEqual(["shares"]);
  await box(page, "password").fill("right");
  await expect(box(page, "connect")).toBeEnabled();
});

test("a server's key is asked about before the password goes, and saved only once it works", async ({ page }) => {
  const { tried, saved } = await open(page, {
    test: (f) =>
      f.source.protocol !== "sftp"
        ? undefined
        : f.host_key === "SHA256:abc"
          ? OK
          : { body: { ok: false, error: "Sign-in failed: unknown server key", reason: "source_host_key", host_key: "SHA256:abc" } },
  });
  await add(page);
  await box(page, "linux").click();
  await box(page, "address").fill("192.0.2.20");
  await box(page, "user").fill("me");
  await box(page, "password").fill("hunter2");
  await box(page, "connect").click();
  await expect(box(page, "key")).toContainText("SHA256:abc");
  await shot(page, "6-key");
  expect(saved()).toBeNull();
  await page.getByRole("button", { name: "Trust this server" }).click();
  await expect(page.getByText("is connected with SFTP")).toBeVisible();
  expect(tried).toEqual(["sftp", "sftp"]);
  expect(saved()).toMatchObject({ host_key: "SHA256:abc", source: { protocol: "sftp" } });
});

test("a sign-in in the address moves out of sight, and is never sent unencrypted unasked", async ({ page }) => {
  const { tried } = await open(page, {
    test: (f) => (f.source.protocol === "ftp" ? OK : { body: { ok: false, error: "TLS: 502", reason: "source_error" } }),
  });
  await add(page);
  await box(page, "phone").click();
  await box(page, "address").fill("ftp://me:hunter2@192.0.2.30:2121");
  await box(page, "address").blur();
  await expect(box(page, "address")).toHaveValue("ftp://192.0.2.30:2121");
  await expect(box(page, "user")).toHaveValue("me");
  await expect(box(page, "password")).toHaveAttribute("type", "password");
  await box(page, "connect").click();
  await expect(box(page, "clear")).toContainText("not encrypted");
  await shot(page, "7-unencrypted");
  expect(tried).toEqual(["ftps"]);
  await page.getByRole("button", { name: "Try FTP" }).click();
  await expect(page.getByText("is connected with FTP.")).toBeVisible();
});

test("nothing answers: it says what to turn on, and every field is one step away", async ({ page }) => {
  await open(page);
  await add(page);
  await box(page, "synology").click();
  await box(page, "address").fill("192.0.2.20");
  await box(page, "user").fill("me");
  await box(page, "connect").click();
  await expect(box(page, "silent")).toContainText("Control Panel › File Services › SMB");
  await shot(page, "8-silent");
  await box(page, "every-field").click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByLabel("Kind of server")).toHaveValue("smb");
  await expect(dialog.getByLabel("Server", { exact: true })).toHaveValue("192.0.2.20");
  await expect(dialog.getByLabel("User name (empty for guest)")).toHaveValue("me");
});

for (const [name, lang] of [
  ["en", undefined],
  ["de", "de"],
  ["ar", "ar"],
] as const) {
  test(`fits a phone (${name})`, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await open(page, { lang });
    const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
    await add(page);
    await expect(box(page, "picker")).toBeVisible();
    expect(await fits()).toBe(true);
    await shot(page, `9-phone-${name}-places`);
    await box(page, "synology").click();
    await box(page, "address").fill("192.0.2.20");
    await shot(page, `9-phone-${name}-form`);
    await box(page, "connect").click();
    await expect(box(page, "silent")).toBeVisible();
    await expect(box(page, "silent")).toBeInViewport({ ratio: 0.9 });
    expect(await fits()).toBe(true);
    await shot(page, `9-phone-${name}-silent`);
  });
}

test("an SMB address stays one: nothing but SMB gets the password", async ({ page }) => {
  const { tried, saved } = await open(page, { test: (f) => (f.source.protocol === "smb" ? OK : undefined) });
  await add(page);
  // SFTP is the first a Linux computer is asked.
  await box(page, "linux").click();
  await box(page, "address").fill("smb://192.0.2.20/Games");
  await box(page, "address").blur();
  await expect(box(page, "address")).toHaveValue("smb://192.0.2.20");
  await box(page, "user").fill("me");
  await box(page, "password").fill("hunter2");
  await box(page, "connect").click();
  await expect(page.getByText("is connected with SMB")).toBeVisible();
  expect(tried).toEqual(["smb"]);
  expect(saved()).toMatchObject({ source: { protocol: "smb", host: "192.0.2.20", share: "Games" } });
});

test("cancelled while it is being saved, a place is not kept", async ({ page }) => {
  await open(page, { test: (f) => (f.source.protocol === "smb" ? OK : undefined) });
  let release = () => {};
  const held = new Promise<void>((r) => (release = r));
  const removed: string[] = [];
  await page.route("**/api/sources", async (route) => {
    if (route.request().method() === "POST") await held;
    await route.fallback();
  });
  await page.route("**/api/sources/new-1a2b", async (route) => {
    removed.push(route.request().method());
    await route.fulfill({ json: {} });
  });
  await add(page);
  await box(page, "linux").click();
  await box(page, "address").fill("smb://192.0.2.20/Games");
  const saving = page.waitForRequest((r) => r.method() === "POST" && r.url().endsWith("/api/sources"));
  await box(page, "connect").click();
  await saving;
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  release();
  await expect.poll(() => removed).toEqual(["DELETE"]);
  await expect(page.getByText("is connected with SMB")).toHaveCount(0);
});
