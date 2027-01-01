// Shared Folders in a real browser, against a made-up engine: no engine runs, no server or
// console is contacted.
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const NAS = {
  id: "home-nas-1a2b",
  name: "Home NAS",
  protocol: "smb",
  host: "192.0.2.20",
  port: 445,
  share: "games",
  user: "me",
  start_path: "",
  from_root: false,
  insecure_tls: false,
  has_secret: true,
};

test("a saved source is tested, browsed, and its package goes on the Install list", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path, req) => {
    if (path === "/api/sources") return { body: { sources: [NAS] } };
    if (path === `/api/sources/${NAS.id}/test`) return { body: { ok: true } };
    if (path === "/api/sources/browse") {
      const body = JSON.parse(req.postData() ?? "{}") as { path?: string };
      return body.path === `remote://${NAS.id}/`
        ? {
            body: {
              entries: [
                { name: "PS4", is_dir: true, size: 0, mtime: null },
                { name: "Game One.pkg", is_dir: false, size: 5e9, mtime: null },
              ],
              next_cursor: null,
            },
          }
        : { body: { entries: [], next_cursor: null } };
    }
    return undefined;
  });
  await openScreen(page, "/shared-folders", "Shared Folders");
  await expect(page.getByText("Home NAS", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Test", exact: true }).click();
  await expect(page.getByText("Signed in and read the start folder.")).toBeVisible();

  await page.getByRole("button", { name: "Browse", exact: true }).click();
  // The listing, on the screen itself: adding to the Install list starts the install, and its
  // end (here a failure, nothing answers for it) shows a job message with the same name.
  const screen = page.getByRole("main");
  await expect(screen.getByText("Game One.pkg", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Install Game One.pkg" }).click();
  await expect(page.getByText("Game One.pkg is on the Install list.")).toBeVisible();

  // Into a folder and back.
  await page.getByRole("button", { name: "PS4", exact: true }).click();
  await expect(page.getByText("This folder is empty.")).toBeVisible();
  await page.getByRole("button", { name: "Up one folder" }).click();
  await expect(screen.getByText("Game One.pkg", { exact: true })).toBeVisible();

  expect(asked).toContain("/api/sources/browse");
  expect(errors).toEqual([]);
});

test("adding a source checks the form and sends no password back to the page", async ({ page }) => {
  const { errors } = watchErrors(page);
  let saved: unknown = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/sources" && req.method() === "POST") {
      saved = JSON.parse(req.postData() ?? "{}");
      return { body: NAS };
    }
    if (path === "/api/sources") return { body: { sources: saved ? [NAS] : [] } };
    if (path === "/api/sources/test")
      return {
        body: {
          ok: false,
          error: "Sign-in failed: unknown server key — accept it to connect",
          reason: "source_host_key",
          host_key: "SHA256:abc",
        },
      };
    return undefined;
  });
  await openScreen(page, "/shared-folders", "Shared Folders");
  await expect(page.getByText("Add your NAS, another computer or a cloud drive", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Add a place" }).click();
  await page.getByTestId("place-every-field").click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("button", { name: "Save" })).toBeDisabled();
  await dialog.getByLabel("Name", { exact: true }).fill("Home NAS");
  await dialog.getByLabel("Server", { exact: true }).fill("192.0.2.20");
  await dialog.getByLabel("Share", { exact: true }).fill("games");
  await dialog.getByLabel("User name (empty for guest)").fill("me");
  await dialog.getByLabel("Password", { exact: true }).fill("hunter2");
  await dialog.getByRole("button", { name: "Test" }).click();
  await expect(dialog.getByText("This server's key is new to this app: SHA256:abc", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Home NAS", { exact: true })).toBeVisible();
  expect(saved).toMatchObject({ source: { name: "Home NAS", protocol: "smb", share: "games" }, password: "hunter2" });
  expect(errors).toEqual([]);
});

test("an NFS source takes an export and IDs, no password, and renaming stays off unless ticked", async ({ page }) => {
  const { errors } = watchErrors(page);
  let saved: unknown = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/sources" && req.method() === "POST") {
      saved = JSON.parse(req.postData() ?? "{}");
      return { body: { ...NAS, id: "nfs-1", protocol: "nfs", allow_rename: true } };
    }
    if (path === "/api/sources") return { body: { sources: [] } };
    return undefined;
  });
  await openScreen(page, "/shared-folders", "Shared Folders");
  await page.getByRole("button", { name: "Add a place" }).click();
  await page.getByTestId("place-every-field").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Kind of server").selectOption("nfs");
  await dialog.getByLabel("Name", { exact: true }).fill("Linux box");
  await dialog.getByLabel("Server", { exact: true }).fill("192.0.2.30");
  await dialog.getByLabel("Export (optional)").fill("/srv/games");
  await dialog.getByLabel("User and group ID (optional)").fill("1000:1000");
  await expect(dialog.getByLabel("Password", { exact: true })).toHaveCount(0);
  const allow = dialog.getByRole("checkbox", { name: /Allow renaming/ });
  await expect(allow).not.toBeChecked();
  await allow.check();
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect.poll(() => saved).toMatchObject({
    source: { protocol: "nfs", share: "/srv/games", user: "1000:1000", allow_rename: true },
  });
  expect(errors).toEqual([]);
});

test("a next page that arrives after another folder was opened is not listed there", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const root = `remote://${NAS.id}/`;
  let late: (() => void) | undefined;
  const lateSent = new Promise<void>((done) => (late = done));
  await mockEngine(page, (path) => (path === "/api/sources" ? { body: { sources: [NAS] } } : undefined));
  await page.route(
    (url) => url.pathname === "/api/sources/browse",
    async (route) => {
      const body = JSON.parse(route.request().postData() ?? "{}") as { path?: string; cursor?: string };
      const json = (entries: unknown[], next: string | null) =>
        route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ entries, next_cursor: next }) });
      if (body.path === root && !body.cursor) {
        return json([{ name: "PS4", is_dir: true, size: 0, mtime: null }, { name: "First.pkg", is_dir: false, size: 1, mtime: null }], "page2");
      }
      if (body.path === root) {
        // The slow one: answered only after the other folder is on show.
        await new Promise((r) => setTimeout(r, 1200));
        await json([{ name: "Late.pkg", is_dir: false, size: 1, mtime: null }], null);
        late?.();
        return;
      }
      return json([{ name: "Inside.pkg", is_dir: false, size: 1, mtime: null }], null);
    },
  );
  await openScreen(page, "/shared-folders", "Shared Folders");
  await page.getByRole("button", { name: "Browse", exact: true }).click();
  const screen = page.getByRole("main");
  await expect(screen.getByText("First.pkg", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Show more", exact: true }).click();
  await page.getByRole("button", { name: "PS4", exact: true }).click();
  await expect(screen.getByText("Inside.pkg", { exact: true })).toBeVisible();
  await lateSent;
  await page.waitForTimeout(300);
  await expect(screen.getByText("Late.pkg", { exact: true })).toHaveCount(0);
  await expect(screen.getByText("Inside.pkg", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a file on a source goes to the PS4 in one upload, with no copy made here first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: unknown = null;
  const asked = await mockEngine(page, (path, req) => {
    if (path === "/api/sources") return { body: { sources: [NAS] } };
    if (path === "/api/sources/browse")
      return { body: { entries: [{ name: "Game Two", is_dir: true, size: 0, mtime: null }], next_cursor: null } };
    if (path === "/api/transfers" && req.method() === "POST") {
      sent = JSON.parse(req.postData() ?? "{}");
      return { body: { id: "t1" } };
    }
    return undefined;
  });
  await openScreen(page, "/shared-folders", "Shared Folders");
  await page.getByRole("button", { name: "Browse", exact: true }).click();
  await page.getByRole("button", { name: "Send Game Two to the PS4" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Folder on the PS4").fill("/data/games");
  await dialog.getByRole("button", { name: "Send to PS4" }).click();
  await expect.poll(() => sent).toMatchObject({ src: `remote://${NAS.id}/Game Two`, dest: "/data/games" });
  await expect(page.getByText("Game Two is going to the PS4.", { exact: false })).toBeVisible();
  expect(asked).not.toContain("/api/sources/fetch");
  expect(errors).toEqual([]);
});

test("a cloud drive is added with a key of one's own, and signed in to with the pasted address", async ({ page, context }) => {
  const { errors } = watchErrors(page);
  await context.route("https://accounts.google.com/**", (r) => r.fulfill({ body: "sign in here" }));
  const drive = (signIn: string, account = "") => ({
    id: "my-drive-3c4d",
    name: "My Drive",
    protocol: "gdrive",
    host: "",
    port: 443,
    share: "",
    user: "client-id.example",
    has_secret: true,
    cloud: { sign_in: signIn, account },
  });
  let saved: { source?: Record<string, unknown>; client_secret?: string } | null = null;
  let signedIn = false;
  let pasted: unknown = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/sources/cloud")
      return {
        body: {
          services: [
            { id: "gdrive", name: "Google Drive", available: true, key: "id_and_secret", sign_in: "browser", app_folder: false },
            { id: "onedrive", name: "OneDrive", available: true, key: "id", sign_in: "code", app_folder: false },
            { id: "baidu", name: "Baidu Pan", available: true, key: "id_and_secret", sign_in: "qr", app_folder: true },
            { id: "dropbox", name: "Dropbox", available: false, key: "none", sign_in: "paste", app_folder: false },
          ],
        },
      };
    if (path === "/api/sources" && req.method() === "POST") {
      saved = JSON.parse(req.postData() ?? "{}");
      return { body: drive("none") };
    }
    if (path === "/api/sources") return { body: { sources: saved ? [drive(signedIn ? "ok" : "none", signedIn ? "me@example.test" : "")] : [] } };
    if (path === "/api/sources/my-drive-3c4d/sign-in/finish") {
      pasted = (JSON.parse(req.postData() ?? "{}") as { pasted?: string }).pasted;
      signedIn = true;
      return { body: { status: "done", account: "me@example.test" } };
    }
    if (path === "/api/sources/my-drive-3c4d/sign-in")
      return {
        body: {
          status: "waiting",
          kind: "browser",
          url: "https://accounts.google.com/o/oauth2/v2/auth?client_id=x",
          user_code: "",
          qr: "",
          paste: true,
          expires_in: 600,
        },
      };
    return undefined;
  });
  await openScreen(page, "/shared-folders", "Shared Folders");
  await page.getByRole("button", { name: "Add a place" }).click();
  // One that this version does not offer is not among the places.
  await expect(page.getByTestId("place-dropbox")).toHaveCount(0);
  await page.getByTestId("place-gdrive").click();
  await expect(page.getByLabel("Kind of server")).toHaveValue("gdrive");
  await expect(page.locator("option", { hasText: "Dropbox" })).toHaveCount(0);
  await page.getByLabel("Name", { exact: true }).fill("My Drive");
  await page.getByLabel("Client ID").fill("client-id.example");
  await page.getByLabel("Client secret").fill("not-a-real-secret");
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/cloud-form.png`, fullPage: true });
  await page.getByRole("dialog").getByRole("button", { name: "Sign in", exact: true }).click();

  await expect(page.getByTestId("cloud-sign-in")).toBeVisible();
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/cloud-signin.png`, fullPage: true });
  await page.getByTestId("cloud-paste").fill("http://127.0.0.1:1/?code=abc");
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  await expect(page.getByText("me@example.test").first()).toBeVisible();
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/cloud-list.png`, fullPage: true });

  expect(pasted).toBe("http://127.0.0.1:1/?code=abc");
  expect((saved as { source?: Record<string, unknown> } | null)?.source?.protocol).toBe("gdrive");
  // The page keeps no secret once it is saved.
  expect(await page.content()).not.toContain("not-a-real-secret");
  expect(errors).toEqual([]);
});

test("a cloud drive whose sign-in ends while it is open offers to sign in again", async ({ page }) => {
  let ended = false;
  await mockEngine(page, (path) => {
    if (path === "/api/sources")
      return {
        body: {
          sources: [
            {
              id: "my-drive-3c4d",
              name: "My Drive",
              protocol: "gdrive",
              host: "",
              port: 443,
              share: "",
              user: "client-id.example",
              has_secret: true,
              cloud: { sign_in: ended ? "again" : "ok", account: "me@example.test" },
            },
          ],
        },
      };
    if (path === "/api/sources/browse") {
      ended = true;
      return { status: 502, body: { error: "Sign-in failed: the sign-in has expired", reason: "cloud_signed_out" } };
    }
    return undefined;
  });
  await openScreen(page, "/shared-folders", "Shared Folders");
  const signIn = page.getByRole("button", { name: "Sign in", exact: true });
  await expect(signIn).toHaveCount(0);
  await page.getByRole("button", { name: "Browse", exact: true }).click();
  await expect(signIn).toBeVisible();
});
