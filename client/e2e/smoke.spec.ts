// The app's screens in a real browser, against a made-up engine (fixtures/engine.ts): each one
// renders, shows its title and logs no error. No engine runs and no console is contacted.
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";
import { olderEngine } from "./fixtures/oldEngine";
import { busyHub } from "./fixtures/rooms";

/** The sidebar's screens, by their link (and title, when it differs). */
const SIDEBAR: (string | [string, string])[] = [
  "Home",
  "Play",
  "Bug Report",
  "Games",
  "Upload & Install",
  "Workshop",
  "Save Data",
  "Cheats",
  "Screenshots & Clips",
  "Share",
  "Files",
  "Shared Folders",
  "Volumes",
  "Clean Up",
  ["Console", "Hardware"],
  "Payloads",
  "Accounts",
  "Backup & Restore",
  ["Connection", "Consoles"],
  "Activity & Logs",
  "Notifications",
  "Settings",
  "MCP & API",
  "Help",
];

/** Help's tabs (Help is one screen). */
const HELP_TABS = ["What's new", "About", "FAQ"];

async function clickThrough(page: Page): Promise<void> {
  const nav = page.getByRole("navigation", { name: "Main" });
  for (const entry of SIDEBAR) {
    const [link, title] = typeof entry === "string" ? [entry, entry] : entry;
    await nav.getByRole("link", { name: link, exact: true }).click();
    await expect(page.getByRole("heading", { level: 1, name: title, exact: true })).toBeVisible();
    // With no PS4 on the list, adding one opens by itself there.
    const add = page.getByTestId("consoles-add");
    if (await add.isVisible()) await page.getByTestId("dialog-close").click();
    await expect(add).toHaveCount(0);
  }
  for (const tab of HELP_TABS) {
    await page.getByRole("tab", { name: tab, exact: true }).click();
    await expect(page.getByRole("tab", { name: tab, exact: true })).toHaveAttribute("aria-selected", "true");
    await expect(page.getByRole("heading", { level: 1, name: "Help", exact: true })).toBeVisible();
  }
  // About is the version line under the sidebar (Help's About tab); Thanks is linked from it.
  await page.getByTitle("About", { exact: true }).click();
  await expect(page.getByTestId("about-hero")).toBeVisible();
  await page.getByRole("link", { name: "Thanks, and more ways to support" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Thank you", exact: true })).toBeVisible();
}

test("every screen renders with no PS4 added yet", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  // With no PS4, Play opens on Rooms, which asks the rooms hub.
  await busyHub(page);
  await openScreen(page, "/connection", "Consoles");
  // With none on the list, adding one opens by itself.
  await expect(page.getByTestId("consoles-add")).toBeVisible();
  await page.getByTestId("dialog-close").click();
  await clickThrough(page);
  expect(errors).toEqual([]);
});

test("every screen renders with a PS4 whose helper answers", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/connection", "Consoles");
  await expect(page.getByTestId("console-card-status")).toHaveText(`Online · Home network ${TEST_PS4.addr}`);
  await clickThrough(page);
  // Transfers is Activity & Logs › Tasks › Now.
  await openScreen(page, "/transfers", "Activity & Logs");
  expect(errors).toEqual([]);
  // The screens asked the made-up engine, and only it.
  expect(asked).toContain("/api/ps4/status");
  expect(asked).toContain("/api/transfers");
  expect(asked).toContain("/api/ps4/rp/status");
});

// The apps run on the system's own web engine, and the Mac's goes back to macOS 11: one pattern such
// an engine cannot read, built while the app loads, leaves only a black window.
test("every screen renders on an older Mac's web engine", async ({ page }) => {
  const { errors } = watchErrors(page);
  await olderEngine(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/connection", "Consoles");
  await clickThrough(page);
  expect(errors).toEqual([]);
});

test("an app that cannot start says so where it can be seen", async ({ page }) => {
  await mockEngine(page);
  // The app's scripts fail as they do on an engine that cannot read them.
  await page.route(/\/assets\/.*\.js$/, (r) =>
    r.fulfill({ contentType: "text/javascript", body: 'new RegExp("(");' }),
  );
  await page.goto("/");
  const notice = page.locator("#ps4u-boot-notice");
  await expect(notice).toBeInViewport({ ratio: 1 });
  await expect(notice).toContainText("PS4Upload cannot start in this web view");
  await page.setViewportSize({ width: 360, height: 640 });
  await expect(notice).toBeInViewport({ ratio: 1 });
});

test("the app opens on Home once a PS4 is added, and on the setup steps before", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1, name: "Set up a PS4", exact: true })).toBeVisible();

  await seedConsole(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1, name: "Home", exact: true })).toBeVisible();
  // The console panel: ready, with the PS4's address and the helper's version.
  const panel = page.getByTestId("home-console");
  await expect(panel.getByText("Your PS4 is ready")).toBeVisible();
  await expect(panel.getByText(TEST_PS4.addr)).toBeVisible();
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
  // Temperatures: the CPU's and the SoC's, each under its own name.
  const cpu = page.getByText("CPU", { exact: true }).locator("..");
  await expect(cpu).toContainText("54 °C");
  await expect(page.getByText("SoC", { exact: true }).locator("..")).toContainText("53 °C");
  await expect(page.getByText("No game is open on the PS4")).toBeVisible();
  await expect(page.getByText("Internal storage").first()).toBeVisible();
  await page.getByRole("link", { name: "Upload & Install", exact: true }).last().click();
  await expect(page.getByRole("heading", { level: 1, name: "Upload & Install", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a search on the PS4 finds a file and opens its folder in Files", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/files?view=search", "Files");
  await page.getByLabel("Name", { exact: true }).fill("*.pkg");
  await page.getByRole("button", { name: "Search", exact: true }).click();
  await expect(page.getByText("Game One.pkg", { exact: true })).toBeVisible();
  await expect(page.getByText("1 found. Looked at 40 names in 6 folders.")).toBeVisible();
  expect(asked).toContain("/api/ps4/search");
  // The results as CSV (a download in the browser).
  const file = page.waitForEvent("download");
  await page.getByRole("button", { name: "Export CSV" }).click();
  const csv = readFileSync(await (await file).path(), "utf8");
  expect(csv.split("\r\n")[0]).toBe("path,name,kind,size,modified");
  expect(csv).toContain("Game One.pkg");
  await expect(page.getByText("Saved to your downloads.")).toBeVisible();
  const listed = page.waitForRequest((r) => /\/fs\/list\?.*path=%2Fdata%2Fpkg(&|$)/.test(r.url()));
  await page.getByRole("button", { name: "Open Game One.pkg in Files" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Files", exact: true })).toBeVisible();
  await listed;
  expect(errors).toEqual([]);
});

test("Hardware shows the temperatures and the drives, Connection › Health the checks", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/console", "Hardware");
  await expect(page.getByText("54 °C", { exact: true })).toBeVisible();
  await expect(page.getByText("Internal storage").first()).toBeVisible();
  await page.getByRole("link", { name: "Health Check" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Health Check" })).toBeVisible();
  await expect(page.getByText("The helper is running and answers.")).toBeVisible();
  await expect(page.getByText("GoldHEN's folder is there (/data/GoldHEN).")).toBeVisible();
  // No loader port saved yet: the fix links to Payloads.
  await expect(page.getByText("None saved: payloads go to port 9021, the ELF loader's.")).toBeVisible();
  expect(asked).toContain("/api/ps4/temps");
  expect(asked).toContain("/api/ps4/fs/stat");
  expect(errors).toEqual([]);
});

test("Processes lists what runs, stops a game after asking, and finds the ports in use", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  const list = page.getByTestId("payloads-processes");
  await expect(list.getByText("eboot.bin", { exact: true })).toBeVisible();
  // The helper's own process can't be stopped; system processes stay hidden until asked for.
  await expect(list.getByText("The helper itself", { exact: true })).toBeVisible();
  await expect(list.getByText("SceShellUI", { exact: true })).toHaveCount(0);
  await list.getByRole("button", { name: "Stop eboot.bin" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Stop eboot.bin?" });
  await expect(dialog.getByText("without saving", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(list.getByText("eboot.bin (process 80) was stopped.")).toBeVisible();
  expect(asked).toContain("/api/ps4/process/kill");
  await list.getByRole("button", { name: "Find ports in use" }).click();
  await expect(list.getByText("9130/tcp", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Go live opens as a panel of Play", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/go-live", "Play");
  await expect(page).toHaveURL(/\/play\?panel=go-live$/);
  const panel = page.getByRole("region", { name: "Go live" });
  await expect(panel.getByRole("button", { name: "Hide" })).toHaveAttribute("aria-expanded", "true");
  await expect(panel.getByText("Start Remote Play first", { exact: false })).toBeVisible();
  expect(asked).toContain("/api/stream/status");
  await panel.getByRole("button", { name: "Hide" }).click();
  await expect(page).toHaveURL(/\/play$/);
  expect(errors).toEqual([]);
});

test("Connection renames a saved PS4, stops its helper after asking, and forgets it after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/connection", "Consoles");
  await expect(page.getByTestId("console-card-status")).toHaveText(`Online · Home network ${TEST_PS4.addr}`);

  const card = page.getByTestId("console-card");
  const menu = async (name: string, item: string) => {
    await card.getByRole("button", { name: `Options for ${name}` }).click();
    await page.getByRole("menuitem", { name: item, exact: true }).click();
  };
  await menu(TEST_PS4.name, "Rename");
  const field = page.getByRole("textbox", { name: `New name for ${TEST_PS4.name}` });
  await field.fill("Bedroom");
  await field.press("Enter");
  await expect(card.getByRole("heading", { name: "Bedroom" })).toBeVisible();

  await page.getByRole("button", { name: "Stop helper" }).click();
  const stop = page.getByRole("alertdialog", { name: "Stop the helper?" });
  await stop.getByRole("button", { name: "Stop helper" }).click();
  await expect(page.getByText("The helper is stopped.", { exact: false })).toBeVisible();
  expect(asked).toContain("/api/ps4/shutdown");

  await menu("Bedroom", "Forget");
  const forget = page.getByRole("alertdialog", { name: "Forget Bedroom?" });
  await expect(forget.getByText("Games and saves on the PS4 stay", { exact: false })).toBeVisible();
  await forget.getByRole("button", { name: "Cancel" }).click();
  await expect(card.getByRole("heading", { name: "Bedroom" })).toBeVisible();
  await menu("Bedroom", "Forget");
  await page.getByRole("alertdialog", { name: "Forget Bedroom?" }).getByRole("button", { name: "Forget" }).click();
  await expect(card).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the sidebar switches between saved PS4s", async ({ page }) => {
  const { errors } = watchErrors(page);
  await page.addInitScript((ps4) => {
    window.localStorage.setItem(
      "ps4upload.consoles.v1",
      JSON.stringify({ consoles: [ps4, { addr: "192.0.2.11", name: "Office" }], selected: ps4.addr }),
    );
  }, TEST_PS4);
  await mockEngine(page);
  await openScreen(page, "/console", "Hardware");
  // The list under the brand (all of it: console-switcher.spec.ts).
  const list = page.getByRole("list", { name: "Your PS4s" });
  await expect(list.locator("[aria-current]")).toContainText(TEST_PS4.name);
  await list.getByRole("button", { name: /Office/ }).click();
  await expect(list.locator("[aria-current]")).toContainText("Office");
  // The screen is the same one, now about Office.
  await expect(page).toHaveURL(/#\/console$/);
  await list.getByRole("button", { name: new RegExp(TEST_PS4.name) }).click();
  await expect(list.locator("[aria-current]")).toContainText(TEST_PS4.name);
  expect(errors).toEqual([]);
});

test("Notifications › On the PS4 sends a message to the PS4 and lists what the helper showed", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/notifications", "Notifications");
  await page.getByRole("tab", { name: "On the PS4" }).click();
  await expect(page.getByText("PS4Upload 0.0.2 ready")).toBeVisible();
  await page.getByRole("textbox", { name: "A message for the PS4's screen" }).fill("Dinner is ready");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(page.getByText("Sent: the PS4 shows it now.")).toBeVisible();
  expect(asked).toContain("/api/ps4/toast");
  expect(errors).toEqual([]);
});

test("Files copies a folder as a job, sets permissions and writes a text file", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let jobsAsked = 0;
  const asked = await mockEngine(page, (path) => {
    if (path === "/api/ps4/fs/list")
      return { body: { path: "/data", entries: [{ name: "saves", kind: "dir", size: 0, mtime: 1765000000 }], more: false } };
    if (path === "/api/ps4/jobs") {
      jobsAsked++;
      const state = jobsAsked > 1 ? "done" : "running";
      return { body: { jobs: [{ id: "c0ffee00c0ffee00c0ffee00c0ffee00", kind: "copy", state, done: 5, total: 10 }] } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByRole("button", { name: "More for saves" }).click();
  await page.getByRole("menuitem", { name: "Copy", exact: true }).click();
  const copy = page.getByRole("dialog", { name: "Copy saves" });
  await expect(copy.getByRole("textbox")).toHaveValue("/data/saves copy");
  await copy.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(page.getByText("saves was copied.")).toBeVisible();
  expect(asked).toContain("/api/ps4/fs/copy");

  await page.getByRole("button", { name: "More for saves" }).click();
  await page.getByRole("menuitem", { name: "Permissions", exact: true }).click();
  const perms = page.getByRole("dialog", { name: "Permissions of saves" });
  await expect(perms.getByText("rwxr-xr-x")).toBeVisible();
  await perms.getByRole("button", { name: "Apply" }).click();
  await expect(page.getByText("saves now has permissions 755.")).toBeVisible();

  await page.getByRole("toolbar", { name: "File actions" }).getByRole("button", { name: "More actions" }).click();
  await page.getByRole("menuitem", { name: "New text file" }).click();
  const text = page.getByRole("dialog", { name: "New text file" });
  await text.getByRole("textbox").first().fill("note.txt");
  await text.getByRole("textbox").nth(1).fill("hello");
  await text.getByRole("button", { name: "Save on the PS4" }).click();
  await expect(page.getByText("note.txt was saved on the PS4.")).toBeVisible();
  expect(asked).toContain("/api/ps4/fs/write");
  expect(errors).toEqual([]);
});

test("Hardware ejects a USB drive after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) =>
    path === "/api/ps4/volumes"
      ? {
          body: {
            ok: true,
            volumes: [
              { path: "/user", fs: "ufs", total: 862e9, free: 412e9, writable: true },
              { path: "/mnt/usb0", fs: "exfatfs", total: 64e9, free: 30e9, writable: true },
            ],
          },
        }
      : undefined,
  );
  await openScreen(page, "/console", "Hardware");
  // The USB drive's own Eject (the disc has one too).
  await page.getByRole("button", { name: /^Eject USB drive/ }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("pull it out safely", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Eject", exact: true }).click();
  await expect(page.getByText("can be pulled out now.", { exact: false })).toBeVisible();
  expect(asked).toContain("/api/ps4/usb/eject");
  expect(errors).toEqual([]);
});

test("Hardware finds which registry key a setting changed, read only", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/console", "Hardware");
  await page.getByRole("button", { name: "Read the settings" }).click();
  await expect(page.getByText("812 keys read", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "What changed" }).click();
  await expect(page.getByText("0x02010000")).toBeVisible();
  await expect(page.getByText("1 → 2")).toBeVisible();
  expect(asked).toContain("/api/ps4/registry/diff");
  expect(errors).toEqual([]);
});

test("Health says the PS4's clock is off, and Logs shows the kernel's log", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/connection?tab=health", "Health Check");
  await expect(page.getByText("The PS4's clock is 10 minutes ahead of this computer's.")).toBeVisible();
  await openScreen(page, "/logs", "Activity & Logs");
  await page.getByRole("tab", { name: "Kernel" }).click();
  await expect(page.getByText("hello from the kernel", { exact: false })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Hardware sets the fan threshold after a warning", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/console", "Hardware");
  // Nothing saved: what the PS4 itself says, not a number the app assumes.
  await expect(page.getByText("the PS4 uses its own setting (79 °C)", { exact: false })).toBeVisible();
  await page.getByRole("slider").fill("70");
  await page.getByRole("button", { name: "Apply", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("A lower number makes the fan louder", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(page.getByText("The fan now speeds up at 70 °C.", { exact: false })).toBeVisible();
  expect(asked.filter((p) => p === "/api/ps4/fan").length).toBeGreaterThan(1);
  expect(errors).toEqual([]);
});

test("Files unpacks a .zip on the PS4 as a job", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let jobsAsked = 0;
  const asked = await mockEngine(page, (path) => {
    if (path === "/api/ps4/fs/list")
      return { body: { path: "/data", entries: [{ name: "mods.zip", kind: "file", size: 2048, mtime: 1765000000 }], more: false } };
    if (path === "/api/ps4/jobs") {
      jobsAsked++;
      return {
        body: { jobs: [{ id: "c0ffee00c0ffee00c0ffee00c0ffee01", kind: "extract", state: jobsAsked > 1 ? "done" : "running", done: 1, total: 2 }] },
      };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByRole("button", { name: "Unpack mods.zip" }).click();
  const dialog = page.getByRole("dialog", { name: "Unpack mods.zip" });
  await expect(dialog.getByRole("textbox")).toHaveValue("/data/mods");
  await dialog.getByRole("button", { name: "Unpack", exact: true }).click();
  await expect(page.getByText("mods.zip was unpacked.")).toBeVisible();
  expect(asked).toContain("/api/ps4/fs/extract");
  expect(errors).toEqual([]);
});

test("Users activates a local user offline after a warning", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/accounts", "Accounts");
  await page.getByRole("button", { name: "Activate offline: Player" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("A backup", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Activate offline", exact: true }).click();
  await expect(page.getByText("0123456789abcdef", { exact: false }).first()).toBeVisible();
  expect(asked).toContain("/api/ps4/users/activate");
  expect(errors).toEqual([]);
});

test("Users signs in offline after showing the file, then says to restart", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/accounts", "Accounts");
  await expect(page.getByText("Sign in to PlayStation Network (offline)", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("d375e0ad450ef6b030baa4390e8450b29517e6e7144cdcdf834dc2bb4f9bc126")).toBeVisible();
  await expect(dialog.getByText("118,336 bytes")).toBeVisible();
  await dialog.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(dialog.getByText("Restart the PS4.")).toBeVisible();
  expect(asked).toContain("/api/ps4/np/fetch");
  expect(asked).toContain("/api/ps4/np/signin");
  expect(errors).toEqual([]);
});

test("Play lists its setup steps, ticked from the PS4", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/rp/signed-in"
      ? { body: { ok: true, signed_in: true, user_id: 268435457, name: "Player", has_account: true, paired: null, users: [] } }
      : path === "/api/ps4/np/state"
        ? { body: { ok: true, slot: 1, user_id: 268435457, activated: true, signed_in: true, online_id: "x", files: {} } }
        : undefined,
  );
  await openScreen(page, "/play", "Play");
  await page.getByTestId("play-open-setup").click();
  await expect(page.getByRole("heading", { level: 1, name: "Set up Play" })).toBeVisible();
  const step = (key: string) => page.locator(`[data-step="${key}"]`);
  await expect(step("signin")).toHaveAttribute("data-state", "ok");
  // Only the PS4 shows that Remote Play is on: ticked by hand, and the next step opens.
  await step("service").getByRole("button", { name: "I turned it on" }).click();
  await expect(step("service")).toHaveAttribute("data-state", "ok");
  await expect(step("pair").getByTestId("pin-pair")).toBeVisible();
  expect(errors).toEqual([]);
});

test("Users renames a user, and Delete stays hidden until Settings › Experimental", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/accounts", "Accounts");
  await expect(page.getByText("Switch User › New User", { exact: false })).toBeVisible();
  await expect(page.getByRole("button", { name: "Delete Player" })).toHaveCount(0);
  await page.getByRole("button", { name: "Rename Player" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("New name").fill("Robin");
  await dialog.getByRole("button", { name: "Rename", exact: true }).click();
  await expect(page.getByText("Renamed to Robin", { exact: false })).toBeVisible();
  expect(asked).toContain("/api/ps4/users/rename");
  expect(errors).toEqual([]);
});

test("a console backup runs to the end, and Games reports a game missing from the home screen", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/accounts", "Accounts");
  await page.getByRole("link", { name: "Backup & Restore" }).last().click();
  await expect(page.getByRole("heading", { level: 1, name: "Backup & Restore" })).toBeVisible();
  await page.getByRole("button", { name: "Back up this PS4" }).click();
  await expect(page.getByText("Backed up: 12 files", { exact: false })).toBeVisible();
  expect(asked).toContain("/api/ps4/backup");
  await openScreen(page, "/games", "Games");
  await page.getByRole("button", { name: "Look for missing games" }).click();
  await expect(page.getByText("CUSA00002", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("adding a PS4 on Connection", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/connection", "Consoles");

  // A typo is caught before anything is saved.
  await page.getByLabel("PS4 IP address").fill("192.0.2");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.locator("#add-console-error")).toHaveText(
    "That doesn't look like an IP address. It looks like 192.168.1.50.",
  );

  await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
  await page.getByLabel("Name (optional)").fill(TEST_PS4.name);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("main").getByText(TEST_PS4.name).first()).toBeVisible();
  await expect(page.getByTestId("console-card-status")).toHaveText(`Online · Home network ${TEST_PS4.addr}`);

  // It is kept for the next start.
  const saved = await page.evaluate(() => window.localStorage.getItem("ps4upload.consoles.v1"));
  expect(JSON.parse(saved ?? "{}")).toMatchObject({ consoles: [{ addr: TEST_PS4.addr }], selected: TEST_PS4.addr });
  expect(errors).toEqual([]);
});

test("Settings: arrange the sidebar and keep size and rest mode preferences", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/settings", "Settings");
  await expect(page.getByRole("tab", { name: "App", exact: true })).toHaveAttribute("aria-selected", "true");

  // Hide Cheats and pin Activity & Logs: the sidebar follows (it is right under Home, Play and Rooms).
  const nav = page.getByRole("navigation", { name: "Main" });
  await page.getByLabel("Show Cheats in the sidebar").uncheck();
  await expect(nav.getByRole("link", { name: "Cheats", exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Pin Activity & Logs to the top" }).click();
  await expect(nav.getByRole("link").nth(3)).toHaveText("Activity & Logs");
  await expect(nav.getByText("Pinned", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Reset the sidebar" }).click();
  await expect(nav.getByRole("link", { name: "Cheats", exact: true })).toBeVisible();

  // The search finds a section of either tab.
  await page.getByPlaceholder("Search settings").fill("dark");
  await expect(page.getByTestId("settings-results").getByRole("heading", { name: "Appearance" })).toBeVisible();
  await page.getByPlaceholder("Search settings").fill("rest mode");
  await expect(page.getByTestId("settings-results").getByRole("heading", { name: "This PS4 › Console" })).toBeVisible();
  await page.getByPlaceholder("Search settings").fill("");

  // A bigger size grows the root font.
  await page.getByTestId("ui-scale").getByRole("button", { name: "125%" }).click();
  expect(await page.evaluate(() => getComputedStyle(document.documentElement).fontSize)).toBe("22.5px");

  await page.getByRole("tab", { name: "This PS4" }).click();
  await page.getByTestId("rest-after-jobs").check();
  const saved = await page.evaluate(() => window.localStorage.getItem("ps4upload.settings.v1"));
  expect(JSON.parse(saved ?? "{}")).toMatchObject({ restAfterJobs: false, uiScale: 1.25 });
  // This PS4's own: no other has it.
  const own = await page.evaluate(() => window.localStorage.getItem("ps4upload.console_settings.v1"));
  expect(Object.values(JSON.parse(own ?? "{}"))).toEqual([{ restAfterJobs: true }]);
  expect(errors).toEqual([]);
});

test("the setup steps add a PS4, send the helper to the picked port and see it answer", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  // The helper is not running until it is sent: the made-up status says so with a 502.
  allow(/Failed to load resource: the server responded with a status of 502/);
  let sent = "";
  await mockEngine(page, (path, req) => {
    if (path === "/api/payload/send") {
      sent = req.url();
      return { body: { ok: true, bytes: 1000, port: 9021 } };
    }
    if (path === "/api/ps4/status" && !sent) {
      return { status: 502, body: { error: "nothing answers on port 9130", reason: "helper_not_running" } };
    }
    return undefined;
  });
  await openScreen(page, "/first-run", "Set up a PS4");

  await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByText("Added:")).toBeVisible();
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByTestId("firstrun-ready")).toContainText("Your PS4 is ready.", { timeout: 15000 });
  expect(new URL(sent).searchParams.get("port")).toBe("9021");
  expect(new URL(sent).searchParams.get("host")).toBe(TEST_PS4.addr);

  // The PS4 is kept.
  const saved = await page.evaluate(() => window.localStorage.getItem("ps4upload.consoles.v1"));
  expect(JSON.parse(saved ?? "{}")).toMatchObject({ selected: TEST_PS4.addr });
  await page.getByRole("link", { name: "Go to Home" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Home", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Launch and Close stay hidden until Settings › Experimental turns them on, then ask first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let launchGames = false;
  const launched: string[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/settings/experimental") {
      if (req.method() === "PUT") launchGames = (req.postDataJSON() as { launch_games: boolean }).launch_games;
      return { body: { launch_games: launchGames } };
    }
    if (path === "/api/ps4/games") {
      return { body: { games: [{ title_id: "CUSA00001", name: "Test Game", kind: "game", size: 1e9 }] } };
    }
    if (path === "/api/ps4/apps/launch") {
      launched.push(String((req.postDataJSON() as { title_id: string }).title_id));
      return { body: { ok: true, app_id: 1 } };
    }
    return undefined;
  });
  await openScreen(page, "/games", "Games");
  await expect(page.getByTestId("game-card")).toHaveCount(1);
  await expect(page.getByTestId("card-play")).toHaveCount(0);

  await openScreen(page, "/settings", "Settings");
  const toggle = page.getByTestId("experimental-launch");
  await expect(toggle).toBeEnabled();
  // Checked once the engine said yes.
  await toggle.click();
  await expect(toggle).toBeChecked();
  expect(launchGames).toBe(true);

  await openScreen(page, "/games", "Games");
  // On, the game's card has its own Play.
  await expect(page.getByTestId("card-play")).toHaveAccessibleName("Play: Test Game");
  expect(launched).toEqual([]);
  await page.getByTestId("card-play").click();
  await expect.poll(() => launched).toEqual(["CUSA00001"]);
  await expect(page.getByTestId("card-play")).toHaveAttribute("data-state", "starting");
  expect(errors).toEqual([]);
});

test("Accessibility settings reach the whole app and are kept", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/settings", "Settings");
  const root = page.locator("html");
  await page.getByTestId("a11y-contrast").check();
  await expect(root).toHaveAttribute("data-contrast", "high");
  await page.getByTestId("a11y-motion").getByRole("radio", { name: "None" }).click();
  await expect(root).toHaveAttribute("data-motion", "none");
  await page.getByLabel("Dyslexia-friendly font").check();
  await expect(root).toHaveAttribute("data-dyslexia", "true");
  // A screen reader's live region is there for job results.
  await expect(page.getByTestId("live-announcer")).toHaveAttribute("aria-live", "polite");

  await page.reload();
  await expect(page.getByRole("heading", { level: 1, name: "Settings" })).toBeVisible();
  await expect(root).toHaveAttribute("data-contrast", "high");
  await expect(root).toHaveAttribute("data-motion", "none");
  expect(errors).toEqual([]);
});

test("the command palette opens a screen and ? lists the shortcuts", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/home", "Home");

  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette).toBeVisible();
  await page.getByRole("combobox", { name: /^Search, or just say it/ }).fill("hardw");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: "Hardware", exact: true })).toBeVisible();
  await expect(palette).toHaveCount(0);

  // Each screen is there once.
  await page.keyboard.press("ControlOrMeta+k");
  const rows = page.locator("#command-list").getByRole("option");
  await expect(rows.filter({ hasText: /^Games$/ })).toHaveCount(1);
  await expect(rows.filter({ hasText: /^Thanks & Support$/ })).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(palette).toHaveCount(0);

  // The search button in the sidebar opens it too; Escape closes it.
  await page.getByRole("button", { name: "Search screens and actions" }).click();
  await expect(palette).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(palette).toHaveCount(0);

  await page.keyboard.press("Shift+?");
  const list = page.getByRole("dialog", { name: "Keyboard shortcuts" });
  await expect(list).toContainText("Open the command palette");
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a failure is shown in plain words, with its code on a details line", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  // The browser logs the made-up 502 as a failed resource: that is the point of this test.
  allow(/Failed to load resource: the server responded with a status of 502/);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/games"
      ? {
          status: 502,
          body: {
            error: "The PS4Upload helper is not running on this PS4 (nothing answers on port 9130).",
            reason: "helper_not_running",
          },
        }
      : undefined,
  );
  await openScreen(page, "/games", "Games");
  const alert = page.getByRole("alert").filter({ hasText: "The helper isn't running" });
  await expect(alert).toContainText("The helper isn't running on this PS4. Send it from the Connection screen.");
  await expect(alert).toContainText("Details: helper_not_running");
  // The sentence and the details are two lines.
  const text = await alert.innerText();
  expect(text.split("\n").length).toBeGreaterThanOrEqual(2);
  // What to do next is one click away.
  await page.getByRole("link", { name: "Open Connection" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Consoles", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Collection groups a game, opens its page and finds its extra copy", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const copy = (path: string, extra?: object) => ({
    path,
    file: path.split("/").pop(),
    size: 100,
    content_id: "UP0102-CUSA33878_00-RE2",
    title_id: "CUSA33878",
    title: "Resident Evil 2",
    kind: "game",
    version: "01.00",
    on_ps4: "installed",
    origin: "folder",
    place: path.slice(0, path.lastIndexOf("/")),
    newest: !extra,
    ...extra,
  });
  const title = {
    title_id: "CUSA33878",
    name: "Resident Evil 2",
    state: "update_available",
    installed: { version: "01.04", location: "internal", size: 30, add_ons: 0 },
    newest_version: "01.09",
    copies: [
      copy("/games/re2.pkg"),
      copy("/backup/re2.pkg", { extra: "same", kept: "/games/re2.pkg" }),
      { ...copy("/games/re2-u9.pkg"), kind: "update", version: "01.09", on_ps4: "newer", size: 12 },
    ],
    add_ons: [],
    missing_add_ons: 0,
    size: 212,
    reclaimable: 100,
    install_next: ["/games/re2-u9.pkg"],
    install_next_size: 12,
    merge: { game: "/games/re2.pkg", update: "/games/re2-u9.pkg", version: "01.09" },
  };
  const asked = await mockEngine(page, (path) => {
    switch (path) {
      case "/api/collection/settings":
        return { body: { folders: ["/games", "/backup"], online_covers: true, trash: true } };
      case "/api/collection/library":
        return {
          body: {
            folders: ["/games", "/backup"],
            titles: [title],
            ps4: true,
            totals: { titles: 1, packages: 3, size: 212, reclaimable: 100, update_available: 1 },
          },
        };
      case "/api/collection/games/CUSA33878":
        return { body: { ...title, ps4: true } };
      case "/api/collection/extras":
        return {
          body: {
            sets: [
              {
                title_id: "CUSA33878",
                name: "Resident Evil 2",
                kind: "game",
                reason: "same",
                keep: "/games/re2.pkg",
                keep_version: "01.00",
                extra: [{ path: "/backup/re2.pkg", version: "01.00", size: 100 }],
                bytes: 100,
              },
            ],
            same_bytes: 100,
            older_bytes: 0,
            trash: true,
          },
        };
      default:
        return undefined;
    }
  });
  // The old address opens Games.
  await openScreen(page, "/collection", "Games");
  await expect(page.getByTestId("game-card").getByText("Update 01.09")).toBeVisible();
  await page.getByRole("button", { name: "Resident Evil 2", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Resident Evil 2", exact: true })).toBeVisible();
  await expect(page).toHaveURL(/#\/games\/CUSA33878$/);
  await expect(page.getByText("Copies on this computer: 3")).toBeVisible();
  await expect(page.getByRole("button", { name: "Make one package" })).toBeVisible();
  await page.getByRole("button", { name: "Extra copies" }).click();
  const dialog = page.getByRole("dialog", { name: "Extra copies" });
  await expect(dialog.getByText("/backup/re2.pkg")).toBeVisible();
  // The same package kept elsewhere is picked for removal at first.
  await expect(dialog.getByRole("checkbox").first()).toBeChecked();
  await expect(dialog.getByRole("button", { name: /Move to the trash \(1,/ })).toBeVisible();
  // Deleting for good asks first, with how many and how much; Cancel deletes nothing.
  await dialog.getByLabel("Delete for good instead of moving to the trash").check();
  await dialog.getByRole("button", { name: /Delete for good \(1,/ }).click();
  const sure = page.getByRole("alertdialog", { name: /Delete 1 copies .* for good\?/ });
  await expect(sure.getByText("/backup/re2.pkg")).toBeVisible();
  await sure.getByRole("button", { name: "Cancel" }).click();
  await expect(sure).toBeHidden();
  expect(asked.some((p) => p.includes("/api/collection/extras/remove"))).toBe(false);
  expect(asked).toContain("/api/collection/games/CUSA33878");
  expect(errors).toEqual([]);
});

test("Transfers: pause, resume, send now, a stalled upload and the speed limit", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: string[] = [];
  const base = { addr: TEST_PS4.addr, dest: "/data", files_done: 0, files_total: 1, error: null, reason: null };
  const asked = await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push(path);
    if (path === "/api/transfers")
      return {
        body: {
          transfers: [
            { ...base, id: "t1", src: "/pc/big.pkg", state: "running", bytes_done: 1048576, bytes_total: 4194304, speed_bps: 0, stalled: true, stalled_s: 75 },
            { ...base, id: "t2", src: "/pc/next.pkg", state: "queued", bytes_done: 0, bytes_total: 0, speed_bps: 0 },
            { ...base, id: "t3", src: "/pc/later.pkg", state: "paused", paused_by: "user", bytes_done: 0, bytes_total: 0, speed_bps: 0 },
          ],
          bandwidth_cap_mbps: null,
        },
      };
    if (path === "/api/transfers/settings")
      return { body: { bandwidth_cap_mbps: req.method() === "POST" ? 5 : null } };
    if (/^\/api\/transfers\/t\d\/(pause|resume|send-now)$/.test(path)) return { body: { ok: true } };
    return undefined;
  });
  await openScreen(page, "/transfers", "Activity & Logs");
  await expect(page.getByText("Nothing has moved for 1:15", { exact: false })).toBeVisible();
  await expect(page.getByText("Paused. Resume goes on from what is already on the PS4.")).toBeVisible();
  await page.getByRole("button", { name: "Send now" }).first().click();
  await page.getByRole("button", { name: "Resume" }).click();
  await page.getByRole("button", { name: "Pause" }).first().click();
  await expect.poll(() => posted).toContain("/api/transfers/t2/send-now");
  expect(posted).toContain("/api/transfers/t3/resume");
  expect(posted).toContain("/api/transfers/t1/pause");
  await page.getByLabel("MB/s (empty for no limit)").fill("5");
  await page.getByRole("button", { name: "Set limit" }).click();
  await expect(page.getByText("Uploads keep to 5 MB/s.", { exact: false })).toBeVisible();
  expect(asked).toContain("/api/transfers/settings");
  expect(errors).toEqual([]);
});

test("Install shows the engine's queue; Uninstall and install again asks the engine", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: { path: string; body: unknown }[] = [];
  const item = (p: Record<string, unknown>) => ({
    console: TEST_PS4.addr,
    addr: TEST_PS4.addr,
    kind: "install",
    runs: 1,
    added_at_ms: 1,
    ...p,
  });
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push({ path, body: req.postDataJSON() });
    if (path === "/api/queue")
      return {
        body: {
          items: [
            item({ id: "q1", label: "Old.pkg", status: "failed", code: "already_installed", ps4_code: "0x80990088", title_id: "CUSA00001", request: { src: "/pc/Old.pkg" } }),
            item({ id: "q2", label: "New.pkg", status: "running", phase: "installing", request: { src: "/pc/New.pkg" }, info: { type: "PS4GD", size: 100 }, progress: { transferred: 40, length: 100 } }),
            item({ id: "q3", label: "Later.pkg", status: "queued", position: 0, request: { path: "/data/pkg/Later.pkg" } }),
            { id: "q4", console: TEST_PS4.addr, addr: TEST_PS4.addr, kind: "upload", label: "Saves", status: "paused", position: 1, runs: 1, request: { src: "/pc/Saves", dest: "/data" } },
          ],
          consoles: [{ console: TEST_PS4.addr, state: "running" }],
        },
      };
    if (/^\/api\/queue\/q\d\/(resume|remove|pause|move)$/.test(path)) return { body: { ok: true } };
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByText("Old.pkg")).toBeVisible();
  await expect(page.getByText("40 B / 100 B (40%)")).toBeVisible();
  await page.getByRole("button", { name: "Uninstall and install again" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Uninstall and install", exact: true }).click();
  await expect.poll(() => posted.map((p) => p.path)).toContain("/api/queue/q1/resume");
  expect(posted.find((p) => p.path === "/api/queue/q1/resume")?.body).toEqual({ reinstall: true });

  // The same queue on Transfers, with the upload waiting too.
  await openScreen(page, "/transfers", "Activity & Logs");
  const queue = page.locator("section").filter({ has: page.getByRole("heading", { name: "Queue", exact: true }) });
  await expect(queue.getByText("Later.pkg")).toBeVisible();
  await expect(queue.getByText("Saves")).toBeVisible();
  await page.getByRole("button", { name: "Move Saves up" }).click();
  await expect.poll(() => posted.map((p) => p.path)).toContain("/api/queue/q4/move");
  expect(posted.find((p) => p.path === "/api/queue/q4/move")?.body).toEqual({ position: 0 });
  expect(errors).toEqual([]);
});

test("Saves: automatic backups turn on for this PS4, and a game's versions can be put back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: { path: string; body: unknown }[] = [];
  let on = false;
  const auto = () => ({
    settings: { enabled: on, dir: "", keep: 5, interval_minutes: 60, when_seen: true, consoles: on ? [TEST_PS4.addr] : [] },
    dir: "/home/me/.ps4upload/save-backups",
    consoles: on
      ? [{ addr: TEST_PS4.addr, running: false, last_pass_ms: 1767225600000, next_pass_ms: 1767229200000, last: { at_ms: 1767225600000, backed_up: [{ title_id: "CUSA00001", folder: "/b" }], unchanged: 2, waiting: [] } }]
      : [],
  });
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push({ path, body: req.postDataJSON() });
    if (path === "/api/ps4/saves/auto") {
      if (req.method() === "POST") on = true;
      return { body: auto() };
    }
    if (path === "/api/ps4/saves")
      return { body: { titles: [{ user: "10c8cf6e", title_id: "CUSA00001", size: 100, saves: [{ name: "SAVE0", size: 100, complete: true }] }] } };
    if (path === "/api/ps4/saves/backups")
      return {
        body: {
          dir: "/home/me/.ps4upload/save-backups",
          backups: [
            { title_id: "CUSA00001", folder: "/b/CUSA00001/20261208-093000-auto", created: "20261208-093000", auto: true, before_restore: false, console: TEST_PS4.addr, users: ["10c8cf6e"], files: 2, bytes: 100 },
          ],
        },
      };
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByLabel("Back up this PS4's saves by themselves").click();
  await expect(page.getByLabel("Back up this PS4's saves by themselves")).toBeChecked();
  await expect.poll(() => posted.find((p) => p.path === "/api/ps4/saves/auto")?.body).toEqual({
    enabled: true,
    add_console: TEST_PS4.addr,
  });
  await expect(page.getByText("Games backed up: 1.")).toBeVisible();
  await page.getByRole("button", { name: "Restore…" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("/b/CUSA00001/20261208-093000-auto")).toBeVisible();
  await expect(dialog.getByText("Automatic", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Put back" }).click();
  // The restore asks first, with the folder filled in.
  await expect(page.getByRole("dialog").getByText("/b/CUSA00001/20261208-093000-auto", { exact: false }).first()).toBeVisible();
  expect(errors).toEqual([]);
});

test("Settings: an automation is added and changed, shown with its last run, and run by hand", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: { path: string; body: Record<string, unknown> }[] = [];
  const tasks: unknown[] = [
    {
      id: "s1",
      label: "Look for leftovers",
      action: "cleanup_scan",
      addr: TEST_PS4.addr,
      repeat: "weekly",
      time: "03:00",
      weekdays: [0, 6],
      enabled: true,
      armed_ms: 1,
      last_due_ms: 0,
      next_ms: 1767229200000,
      running: false,
      last: { at_ms: 1767225600000, ok: true, message: "x", figures: { items: 2, bytes: 2048 } },
      missed_ms: 1767139200000,
    },
  ];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push({ path, body: req.postDataJSON() ?? {} });
    if (path === "/api/schedules") {
      if (req.method() === "POST") {
        const b = req.postDataJSON() as Record<string, unknown>;
        const t = { id: "s2", label: "Automation", action: "steps", enabled: true, running: false, weekdays: [], ...b };
        tasks.push(t);
        return { status: 201, body: t };
      }
      return { body: { tz_offset_min: 0, tasks } };
    }
    if (/^\/api\/schedules\/s\d(\/run|\/remove)?$/.test(path)) return { body: { ok: true, started: true } };
    return undefined;
  });
  await openScreen(page, "/settings", "Settings");
  await expect(page.getByText("Leftovers found: 2 (2.00 KiB). Nothing was deleted: see Clean Up.", { exact: false })).toBeVisible();
  await expect(page.getByText("Sun, Sat at 03:00", { exact: false })).toBeVisible();
  await expect(page.getByText("the engine was not running then", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Run now" }).click();
  await expect.poll(() => posted.map((p) => p.path)).toContain("/api/schedules/s1/run");

  // A night: what to do, where the packages are, and when.
  await page.getByRole("button", { name: "Add an automation" }).click();
  const form = page.getByTestId("automation-form");
  await form.getByLabel("Time", { exact: true }).fill("04:15");
  await form.getByLabel("Install new packages from a folder").check();
  await expect(form.getByText("Pick a folder on the computer PS4Upload runs on.")).toBeVisible();
  await expect(form.getByRole("button", { name: "Save" })).toBeDisabled();
  await form.getByLabel("Folder on the computer PS4Upload runs on").fill("/games/new");
  await form.getByRole("button", { name: "Save" }).click();
  await expect.poll(() => posted.find((p) => p.path === "/api/schedules")?.body).toMatchObject({
    steps: [{ do: "wake" }, { do: "install_folder", path: "/games/new" }, { do: "back_up_saves" }, { do: "rest" }],
    addr: TEST_PS4.addr,
    repeat: "daily",
    time: "04:15",
  });
  const sent = posted.find((p) => p.path === "/api/schedules")?.body;
  expect(typeof sent?.tz_offset_min).toBe("number");
  expect(typeof sent?.tz).toBe("string");

  // A task from before there were steps opens as what it does, and a new name leaves that alone.
  await page.getByTestId("automation").first().getByRole("button", { name: "Change" }).click();
  await expect(form.getByLabel("Look for leftovers")).toBeChecked();
  await expect(form.getByLabel("Wake the PS4")).not.toBeChecked();
  await form.getByLabel("Name (optional)").fill("Sundays");
  await form.getByRole("button", { name: "Save" }).click();
  await expect.poll(() => posted.find((p) => p.path === "/api/schedules/s1")?.body).toMatchObject({ label: "Sundays" });
  expect(posted.find((p) => p.path === "/api/schedules/s1")?.body.steps).toBeUndefined();
  expect(errors).toEqual([]);
});

test("Health: the network check and a speed test give plain advice", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let looks = 0;
  await mockEngine(page, (path, req) => {
    if (path === "/api/net/doctor")
      return { body: { host: { iface: "en1", kind: "wifi", mtu: 1500 }, in_container: false, reply_ms: 3, reply_samples: 5 } };
    if (path === "/api/net/speed-test" && req.method() === "POST")
      return { status: 202, body: { id: "n1", state: "running", phase: "upload", bytes: 33554432, moved: 0 } };
    if (path === "/api/net/speed-test/n1") {
      looks += 1;
      return looks < 2
        ? { body: { id: "n1", state: "running", phase: "download", bytes: 33554432, moved: 1048576 } }
        : { body: { id: "n1", state: "done", phase: "done", bytes: 33554432, moved: 0, up_bps: 3145728, down_bps: 6291456, cleaned: true } };
    }
    if (path === "/api/transfers/settings") return { body: { bandwidth_cap_mbps: null } };
    return undefined;
  });
  // The old address still opens it.
  await openScreen(page, "/health", "Health Check");
  await page.getByRole("button", { name: "Check the connection" }).click();
  await expect(page.getByText("This computer reaches the PS4 over Wi-Fi.", { exact: false })).toBeVisible();
  await page.getByLabel("Test size").selectOption("32");
  await page.getByRole("button", { name: "Run a speed test" }).click();
  await expect(page.getByText("To the PS4: 3.00 MiB/s", { exact: false })).toBeVisible();
  await expect(page.getByText("slow for a home network", { exact: false })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a game's next packages can go to another saved PS4 too", async ({ page }) => {
  const { errors } = watchErrors(page);
  await page.addInitScript(() => {
    window.localStorage.setItem(
      "ps4upload.consoles.v1",
      JSON.stringify({
        consoles: [
          { addr: "192.0.2.10", name: "Living room" },
          { addr: "192.0.2.11", name: "Bedroom" },
        ],
        selected: "192.0.2.10",
      }),
    );
  });
  const title = {
    title_id: "CUSA33878",
    name: "Resident Evil 2",
    state: "update_available",
    installed: { version: "01.04", location: "internal", size: 30, add_ons: 0 },
    newest_version: "01.09",
    copies: [
      { path: "/games/re2-u9.pkg", file: "re2-u9.pkg", size: 12, title_id: "CUSA33878", kind: "update", version: "01.09", on_ps4: "newer", origin: "folder", place: "/games" },
    ],
    add_ons: [],
    missing_add_ons: 0,
    size: 12,
    reclaimable: 0,
    install_next: ["/games/re2-u9.pkg"],
    install_next_size: 12,
  };
  const queued: string[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/api/queue") && r.method() === "POST") queued.push((r.postDataJSON() as { addr: string }).addr);
  });
  await mockEngine(page, (path) => {
    if (path === "/api/collection/games/CUSA33878") return { body: { ...title, ps4: true } };
    if (path === "/api/ps4/install/preflight") return { body: { ok: true, items: [{ path: "/games/re2-u9.pkg", ok: true, checks: [] }] } };
    if (path === "/api/queue") return { body: { id: "q1", addr: "192.0.2.10", kind: "install", state: "waiting", request: {} } };
    return undefined;
  });
  await page.goto("/#/games/CUSA33878");
  // The selected PS4 from the next step, the other one from its own row.
  await page.getByTestId("game-next-step").getByRole("button", { name: "Install (1)" }).click();
  await expect.poll(() => [...queued]).toEqual(["192.0.2.10"]);
  await page.getByRole("button", { name: "Install: Bedroom" }).click();
  await expect.poll(() => [...queued].sort()).toEqual(["192.0.2.10", "192.0.2.11"]);
  expect(errors).toEqual([]);
});

test("Rename files can put each game in its own folder, and Undo puts it back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const path = "/games/re2.pkg";
  const moved = "/games/CUSA33878 - Resident Evil 2/Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg";
  const title = {
    title_id: "CUSA33878",
    name: "Resident Evil 2",
    state: "installed",
    newest_version: "01.00",
    copies: [
      {
        path,
        file: "re2.pkg",
        size: 100,
        content_id: "UP0102-CUSA33878_00-RE2",
        title_id: "CUSA33878",
        title: "Resident Evil 2",
        kind: "game",
        version: "01.00",
        on_ps4: "installed",
        origin: "folder",
        place: "/games",
        newest: true,
      },
    ],
    add_ons: [],
    missing_add_ons: 0,
    size: 100,
    reclaimable: 0,
    install_next: [],
    install_next_size: 0,
  };
  const bodies: { folders?: boolean; apply?: boolean }[] = [];
  const undone: unknown[] = [];
  await mockEngine(page, (p, req) => {
    if (p === "/api/collection/games/CUSA33878") return { body: { ...title, ps4: true } };
    if (p === "/api/library/rename") {
      const b = req.postDataJSON() as { folders?: boolean; apply?: boolean };
      bodies.push(b);
      const state = b.apply ? "renamed" : "rename";
      const to = b.folders ? moved : "/games/Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg";
      return {
        body: {
          pattern: "x",
          apply: !!b.apply,
          renamed: b.apply ? 1 : 0,
          items: [{ path, from: "re2.pkg", to: to.split("/").pop(), new_path: to, state }],
        },
      };
    }
    if (p === "/api/library/rename/undo") {
      undone.push(req.postDataJSON());
      return { body: { undone: 1, failed: [] } };
    }
    return undefined;
  });
  await page.goto("/#/games/CUSA33878");
  await page.getByRole("button", { name: "Rename files" }).click();
  const dialog = page.getByRole("dialog", { name: "Rename package files" });
  await dialog.getByRole("checkbox", { name: "Put each game in its own folder" }).check();
  await expect.poll(() => bodies.some((b) => b.folders === true && !b.apply)).toBe(true);
  await dialog.getByRole("button", { name: "Rename 1" }).click();
  await expect.poll(() => bodies.some((b) => b.folders === true && b.apply === true)).toBe(true);
  await dialog.getByTestId("rename-undo").click();
  await expect(dialog.getByText("Put back: 1")).toBeVisible();
  expect(undone).toEqual([{ moves: [{ from: moved, to: path }] }]);
  expect(errors).toEqual([]);
});

test("Files installs every picked package at once", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const queued: string[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/api/queue") && r.method() === "POST")
      queued.push((r.postDataJSON() as { request: { path: string } }).request.path);
  });
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/fs/list")
      return {
        body: {
          path: "/data/pkg",
          entries: [
            { name: "a.pkg", kind: "file", size: 10, mtime: 1765000000 },
            { name: "b.pkg", kind: "file", size: 10, mtime: 1765000000 },
            { name: "notes.txt", kind: "file", size: 1, mtime: 1765000000 },
          ],
          more: false,
        },
      };
    if (path === "/api/queue") return { body: { id: "q1", addr: "192.0.2.10", kind: "install", state: "waiting", request: {} } };
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata%2Fpkg");
  await page.getByRole("checkbox", { name: "Select all" }).check();
  await page.getByRole("button", { name: "Install (2)" }).click();
  await expect(page.getByText("Packages on the install list: 2.")).toBeVisible();
  await expect.poll(() => queued).toEqual(["/data/pkg/a.pkg", "/data/pkg/b.pkg"]);
  expect(errors).toEqual([]);
});

test("an upload asks before replacing a file already in the folder", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const sent: string[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/api/transfers") && r.method() === "POST") sent.push((r.postDataJSON() as { src: string }).src);
  });
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/fs/list")
      return { body: { path: "/data", entries: [{ name: "game.pkg", kind: "file", size: 10, mtime: 1765000000 }], more: false } };
    if (path === "/api/transfers") return { body: { id: "t1" } };
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await expect(page.getByText("game.pkg")).toBeVisible();
  const byPath = async (src: string) => {
    await page.getByRole("button", { name: "Other ways to add" }).click();
    await page.getByTestId("files-add-by-path").click();
    await page.getByRole("dialog").getByRole("textbox").fill(src);
    await page.getByRole("button", { name: "Upload here" }).click();
  };
  // Left out: nothing is sent.
  await byPath("/home/me/game.pkg");
  const ask = page.getByRole("alertdialog", { name: "Already in this folder: 1" });
  await expect(ask).toBeVisible();
  await ask.getByRole("button", { name: "Leave these out" }).click();
  expect(sent).toEqual([]);
  // Replaced: sent.
  await byPath("/home/me/game.pkg");
  await page.getByRole("alertdialog", { name: "Already in this folder: 1" }).getByRole("button", { name: "Replace" }).click();
  await expect.poll(() => sent).toEqual(["/home/me/game.pkg"]);
  expect(errors).toEqual([]);
});

test("a folder's Properties can measure its size on the PS4", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let polls = 0;
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/fs/list")
      return { body: { path: "/data", entries: [{ name: "games", kind: "dir", size: 0, mtime: 1765000000 }], more: false } };
    if (path === "/api/ps4/disk-usage")
      return { body: { id: "du1", path: "/data/games", state: "running", files: 3, bytes: 3_000_000, skipped: 0 } };
    if (path === "/api/ps4/disk-usage/du1") {
      polls++;
      return { body: { id: "du1", path: "/data/games", state: "done", files: 12, bytes: 5_000_000_000, skipped: 0 } };
    }
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByRole("button", { name: "More for games" }).click();
  await page.getByRole("menuitem", { name: "Properties" }).click();
  const size = page.getByTestId("folder-size");
  await size.getByRole("button", { name: "Measure" }).click();
  await expect(size).toContainText("in 12 files");
  expect(polls).toBeGreaterThan(0);
  expect(errors).toEqual([]);
});

test("Properties of a folder that was measured before says its size at once", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/fs/list")
      return { body: { path: "/data", entries: [{ name: "games", kind: "dir", size: 0, mtime: 1765000000 }], more: false } };
    if (path === "/api/ps4/folder-sizes")
      return {
        body: {
          dir: "/data",
          self: null,
          children: { games: { bytes: 5_000_000_000, files: 12, measured_at_ms: 1765000000000, source: "measured", partial: false } },
          queue: { rev: 1, running: null, queued: [], last_error: null, keep_fresh: false },
        },
      };
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByRole("button", { name: "More for games" }).click();
  await page.getByRole("menuitem", { name: "Properties" }).click();
  await expect(page.getByTestId("folder-size")).toContainText("in 12 files");
  expect(errors).toEqual([]);
});

test("a payload playlist is made, put in order and kept", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => {
    window.localStorage.setItem(
      "ps4upload.payloads.v1",
      JSON.stringify({
        recent: [
          { path: "/p/ftp.elf", lastSent: 2, port: 9021, ok: true },
          { path: "/p/hen.bin", lastSent: 1, port: 9021, ok: true },
        ],
        ports: {},
      }),
    );
  });
  await mockEngine(page);
  await page.goto("/#/payloads?tab=send");
  await page.getByRole("button", { name: "New playlist" }).click();
  const list = page.getByTestId("playlist");
  // Nothing to send yet.
  await expect(list.getByRole("button", { name: "Run", exact: true })).toBeDisabled();
  await list.getByRole("combobox", { name: "Recent payloads" }).selectOption({ label: "ftp.elf" });
  await list.getByRole("combobox", { name: "Recent payloads" }).selectOption({ label: "hen.bin" });
  const steps = list.getByRole("listitem");
  await expect(steps).toHaveText([/01.*ftp\.elf/, /02.*hen\.bin/]);
  await steps.nth(1).getByRole("button", { name: "Move up" }).click();
  await expect(steps).toHaveText([/01.*hen\.bin/, /02.*ftp\.elf/]);
  // The web page sends them too: they are files on the engine's computer.
  await expect(list.getByRole("button", { name: "Run", exact: true })).toBeEnabled();
  // Kept, name and all.
  await list.getByRole("button", { name: "New playlist" }).click();
  await list.getByRole("textbox", { name: "Playlist name" }).fill("Every start");
  await list.getByRole("textbox", { name: "Playlist name" }).press("Enter");
  await page.reload();
  await expect(list.getByRole("button", { name: "Every start" })).toBeVisible();
  await expect(steps).toHaveText([/01.*hen\.bin/, /02.*ftp\.elf/]);
  expect(errors).toEqual([]);
});

test("a slow upload links to the network check", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/transfers"
      ? {
          body: {
            transfers: [
              {
                id: "t1",
                addr: "192.0.2.10",
                src: "/home/me/game.pkg",
                dest: "/data",
                state: "running",
                bytes_done: 10_000_000,
                bytes_total: 100_000_000,
                files_done: 0,
                files_total: 1,
                speed_bps: 1_000_000,
              },
            ],
          },
        }
      : undefined,
  );
  await page.goto("/#/activity?tab=tasks&view=now");
  await page.getByRole("link", { name: "Why so slow? Check the network" }).click();
  await expect(page).toHaveURL(/#\/connection\?tab=health&focus=network$/);
  await expect(page.getByRole("button", { name: "Check the connection" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Files shows this computer beside the PS4 and uploads picked files into the open folder", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const sent: { src: string; dest: string }[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/api/transfers") && r.method() === "POST") sent.push(r.postDataJSON() as { src: string; dest: string });
  });
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/fs/list") return { body: { path: "/data", entries: [], more: false } };
    if (path === "/api/local/roots") return { body: { roots: [{ path: "/Users/me", name: "me", kind: "home" }] } };
    if (path === "/api/local/list") {
      const p = new URL(req.url()).searchParams.get("path");
      return p === "/Users/me"
        ? { body: { path: "/Users/me", parent: "/Users", entries: [{ name: "Games", kind: "dir", size: 0, mtime: 0 }] } }
        : { body: { path: "/Users/me/Games", parent: "/Users/me", entries: [{ name: "re2.pkg", kind: "file", size: 1000, mtime: 0 }] } };
    }
    if (path === "/api/transfers") return { body: { id: "t1" } };
    return undefined;
  });
  await page.goto("/#/files?path=%2Fdata");
  await page.getByTestId("files-two-pane").click();
  const pane = page.getByTestId("local-pane");
  await pane.getByRole("button", { name: "Games" }).click();
  await pane.getByRole("checkbox", { name: "Select re2.pkg" }).check();
  await pane.getByRole("button", { name: "Upload 1 to /data" }).click();
  await expect.poll(() => sent).toEqual([{ addr: "192.0.2.10", src: "/Users/me/Games/re2.pkg", dest: "/data" }]);
  expect(errors).toEqual([]);
});

test("Home's Power card asks before a restart and sends it", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const ops: string[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/api/ps4/power") && r.method() === "POST") ops.push((r.postDataJSON() as { op: string }).op);
  });
  await mockEngine(page, (path) => (path === "/api/ps4/power" ? { body: { ok: true } } : undefined));
  await openScreen(page, "/home", "Home");
  await page.getByRole("button", { name: "Restart" }).click();
  const ask = page.getByRole("alertdialog", { name: "Confirm Restart" });
  await expect(ask).toContainText("A restart ends the jailbreak");
  await ask.getByRole("button", { name: "Restart" }).click();
  await expect(page.getByText("The PS4 is restarting.", { exact: false })).toBeVisible();
  expect(ops).toEqual(["reboot"]);
  expect(errors).toEqual([]);
});

test("Connection says when the PS4's helper is newer than the app", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/status" ? { body: { ok: true, firmware: "9.00", model: "CUH-7215B", version: "99.0.0", paired: true } } : undefined,
  );
  await openScreen(page, "/connection", "Consoles");
  await expect(page.getByTestId("helper-newer")).toContainText("runs helper v99.0.0, newer than this app");
  expect(errors).toEqual([]);
});

test("Saves lists a USB drive's saves and restores one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const imported: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves/usb")
      return {
        body: {
          drives: [
            {
              usb: "/mnt/usb0",
              titles: [{ account: "1234567890abcdef", folder: "CUSA33878", title_id: "CUSA33878", size: 2048, saves: [{ name: "SAVEDATA00", size: 2048, complete: true }] }],
            },
          ],
        },
      };
    // The user those saves belong to has the account, but was never activated.
    if (path === "/api/ps4/users") return { body: { users: [{ slot: 1, user_id: 0x10000001, name: "Ann", state: { account_id: "1234567890ABCDEF" }, activated: false }] } };
    if (path === "/api/ps4/saves/usb/import") {
      imported.push(req.postDataJSON());
      return { body: { ok: true, title_id: "CUSA33878", safety_backup: "/x", transfers: [], users: ["10000001"], skipped: [] } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  const usb = page.getByTestId("saves-usb");
  await expect(usb.getByText("CUSA33878")).toBeVisible();
  await expect(usb.getByTestId("save-not-activated")).toContainText("Ann · This user isn't activated");
  await usb.getByRole("button", { name: "Restore" }).click();
  // It replaces the saves on the PS4: it asks first, and Cancel does nothing.
  const ask = page.getByRole("alertdialog", { name: "Restore saves" });
  await expect(ask).toContainText("The game's saves on the PS4 now are replaced.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  expect(imported).toEqual([]);
  await usb.getByRole("button", { name: "Restore" }).click();
  await ask.getByRole("button", { name: "Restore" }).click();
  await expect(usb.getByText("Restoring CUSA33878's saves from the drive", { exact: false })).toBeVisible();
  expect(imported).toEqual([{ addr: "192.0.2.10", usb: "/mnt/usb0", account: "1234567890abcdef", folder: "CUSA33878" }]);
  expect(errors).toEqual([]);
});

test("Connection removes PS4Upload from a PS4 after asking, keeping the sign-in backup", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const bodies: { keep_np_backup?: boolean }[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/remove-helper") {
      bodies.push(req.postDataJSON() as { keep_np_backup?: boolean });
      return { body: { ok: true, removed: ["/data/ps4upload/startup.log"], kept: ["/data/ps4upload/ava"], failed: [], helper_stopped: true } };
    }
    return undefined;
  });
  await openScreen(page, "/connection", "Consoles");
  await page.getByTestId("console-card").getByRole("button", { name: `Options for ${TEST_PS4.name}` }).click();
  await page.getByTestId("remove-ps4upload").click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("pairing keys (/data/ps4upload/ava) stay");
  await ask.getByRole("button", { name: "Remove" }).click();
  await expect(page.getByText("PS4Upload is removed from this PS4", { exact: false })).toBeVisible();
  expect(bodies).toEqual([{ addr: "192.0.2.10", keep_np_backup: true }]);
  expect(errors).toEqual([]);
});

test("Connection offers to start the helper with nexHEN when nexHEN is there", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const sets: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/nexhen") return { body: { installed: true, running: true, autoload: false, helper_file: false } };
    if (path === "/api/ps4/nexhen/autoload") {
      sets.push(req.postDataJSON());
      return { body: { installed: true, running: true, autoload: true, helper_file: true } };
    }
    return undefined;
  });
  await openScreen(page, "/connection", "Consoles");
  await expect(page.getByTestId("consoles-restart-row")).toContainText("You send the helper");
  await page.getByTestId("consoles-restart-row-toggle").click();
  const line = page.getByTestId("nexhen-line");
  await expect(line).toContainText("nexHEN is running on this PS4");
  await page.getByTestId("nexhen-autoload").check();
  await expect(page.getByTestId("nexhen-autoload")).toBeChecked();
  await expect(page.getByTestId("consoles-restart-row")).toContainText("The helper starts by itself");
  expect(sets).toEqual([{ addr: "192.0.2.10", on: true }]);
  expect(errors).toEqual([]);
});
