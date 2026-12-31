// Saves in a real browser, against the made-up engine (fixtures/engine.ts): the games with saves,
// a backup of one and of all, a game with nothing left to back up, no saves, and a list that could
// not be read. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const SAVES = {
  body: {
    titles: [
      { user: "10c8cf6e", title_id: "CUSA07211", size: 4096, saves: [{ name: "SAVE0", size: 2048, complete: true }, { name: "SAVE1", size: 2048, complete: false }] },
      { user: "10c8cf6e", title_id: "CUSA00002", size: 1024, saves: [{ name: "SAVE0", size: 1024, complete: true }] },
    ],
  },
};
const GAMES = { body: { games: [{ title_id: "CUSA07211", name: "Game One", version: "01.03", kind: "game", size: 1 }] } };

test("Saves asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("the games with saves are listed by name, with each save", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/saves" ? SAVES : path === "/api/ps4/games" ? GAMES : undefined));
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByText("Games with saves: 2")).toBeVisible();
  await expect(page.getByText("Game One", { exact: true })).toBeVisible();
  // A game the PS4 doesn't name shows its title ID.
  await expect(page.getByText("CUSA00002", { exact: true }).first()).toBeVisible();
  await page.getByText("Show the saves").first().click();
  await expect(page.getByText("SAVE1", { exact: true })).toBeVisible();
  await expect(page.getByText("Incomplete")).toBeVisible();
  expect(errors).toEqual([]);
});

test("Back up copies one game's saves and says where they went", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backup") {
      sent = bodyOf(req);
      return { body: { title_id: "CUSA07211", folder: "/backups/CUSA07211/20261209", files: 2, bytes: 4096 } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Back up", exact: true }).first().click();
  await expect(page.getByText("Saved to /backups/CUSA07211/20261209")).toBeVisible();
  expect(sent).toEqual({ addr: "192.0.2.10", title_id: "CUSA07211" });
  expect(errors).toEqual([]);
});

test("the open game's save is backed up only after a question, the others at once", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const sent: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/apps/running") return { body: { running: true, app_id: 7, title_id: "CUSA07211" } };
    if (path === "/api/ps4/saves/backup") {
      const id = bodyOf(req).title_id;
      sent.push(id);
      return { body: { title_id: id, folder: `/backups/${String(id)}/20261209`, files: 2, bytes: 4096 } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Back up", exact: true }).first().click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("Game One is running");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(ask).toHaveCount(0);
  expect(sent).toEqual([]);

  await page.getByRole("button", { name: "Back up all" }).click();
  await expect(ask).toContainText("Game One is running");
  expect(sent).toEqual(["CUSA00002"]);
  await ask.getByRole("button", { name: "Back up now anyway" }).click();
  await expect(page.getByText("Saved to /backups/CUSA07211/20261209")).toBeVisible();
  expect(sent).toEqual(["CUSA00002", "CUSA07211"]);
  expect(errors).toEqual([]);
});

test("a backup is in the list Restore… opens: no folder is asked for, and the row stays backed up", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const made: object[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backup") {
      expect(bodyOf(req).dest).toBeUndefined();
      const at = new Date();
      const p2 = (n: number) => String(n).padStart(2, "0");
      const created = `${at.getFullYear()}${p2(at.getMonth() + 1)}${p2(at.getDate())}-${p2(at.getHours())}${p2(at.getMinutes())}${p2(at.getSeconds())}`;
      made.push({ title_id: "CUSA07211", folder: `/nas/saves/CUSA07211/${created}`, created, console: "192.0.2.10", users: ["10c8cf6e"], files: 2, bytes: 10 });
      return { body: { title_id: "CUSA07211", folder: `/nas/saves/CUSA07211/${created}`, files: 2, bytes: 10 } };
    }
    if (path === "/api/ps4/saves/backups") return { body: { dir: "/nas/saves", backups: made } };
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByTestId("saves-goes-to")).toHaveText("Backups go to /nas/saves. Change it under Automatic backups.");
  await expect(page.getByTestId("save-backed-up").first()).toHaveText("Not backed up yet");
  await page.getByRole("button", { name: "Back up", exact: true }).first().click();
  await expect(page.getByTestId("save-backed-up").first()).toContainText("Backed up");
  await page.reload();
  await expect(page.getByTestId("save-backed-up").first()).toContainText("Backed up");
  await page.getByRole("button", { name: "Restore…" }).first().click();
  await expect(page.getByRole("dialog", { name: "Backups of Game One" }).getByRole("button", { name: "Put back" })).toHaveCount(1);
  expect(errors).toEqual([]);
});

test("a server that does not answer is not \"no backups\"", async ({ page }) => {
  await seedConsole(page);
  let down = true;
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backups") return { body: { dir: "/b", backups: [] } };
    if (path === "/api/ps4/saves/server") return down ? { status: 502, body: { error: "the server does not answer", reason: "unreachable" } } : { body: { configured: true, backups: [] } };
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Restore…" }).first().click();
  const list = page.getByRole("dialog", { name: "Backups of Game One" });
  await expect(list.getByRole("alert")).toBeVisible();
  await expect(list.getByText("No backups of this game in the backup folder yet.")).toHaveCount(0);
  down = false;
  await list.getByRole("button", { name: "Retry" }).click();
  await expect(list.getByText("No backups of this game in the backup folder yet.")).toBeVisible();
});

test("on a PS4 without the saves, their backups stay on show and say how to put one back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const row = (id: string) => ({ title_id: id, folder: `/b/${id}/20261208-093000`, created: "20261208-093000", users: ["10c8cf6e"], files: 2, bytes: 10 });
  let saves: typeof SAVES | { body: object } = { body: { titles: [] } };
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return saves;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backups") {
      const only = new URL(req.url()).searchParams.get("title_id");
      return { body: { dir: "/b", backups: ["CUSA07211", "CUSA99999"].filter((id) => !only || id === only).map(row) } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByText("Backed up, not on this PS4 (2)")).toBeVisible();
  const missing = page.getByTestId("saves-missing");
  await expect(missing).toContainText("Game One");
  await expect(page.getByText("start the game on the PS4 and save once", { exact: false })).toBeVisible();
  // Saved once: the game is in the list, with Restore…; only the other one is left here.
  saves = SAVES;
  await page.getByRole("button", { name: "Refresh" }).first().click();
  await expect(page.getByText("Backed up, not on this PS4 (1)")).toBeVisible();
  await expect(missing).toContainText("CUSA99999");
  expect(errors).toEqual([]);
});

test("Back up all backs up every game and counts them", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const backedUp: string[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/saves/backup") {
      const id = String(bodyOf(req).title_id);
      backedUp.push(id);
      return { body: { title_id: id, folder: `/backups/${id}`, files: 1, bytes: 1 } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Back up all" }).click();
  await expect(page.getByText("Backed up 2 of 2 games.")).toBeVisible();
  expect(backedUp.sort()).toEqual(["CUSA00002", "CUSA07211"]);
  expect(errors).toEqual([]);
});

test("a game with no saves left to back up is said so", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 404/);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/saves/backup") return { status: 404, body: { error: "no saves", reason: "not_found" } };
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Back up", exact: true }).first().click();
  await expect(page.getByText("This game has no saves to back up now.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("no saves on the PS4: the list says so and Back up all stays off", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/saves" ? { body: { titles: [] } } : undefined));
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByText("No saves on this PS4.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Back up all" })).toBeDisabled();
  expect(errors).toEqual([]);
});

test("a list that could not be read is shown in plain words and retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/saves" ? (fail ? INTERNAL : SAVES) : undefined));
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT }).first()).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).first().click();
  await expect(page.getByText("Games with saves: 2")).toBeVisible();
  expect(errors).toEqual([]);
});

test("saves go to another PS4 only after asking, with both named", async ({ page }) => {
  const { errors } = watchErrors(page);
  await page.addInitScript(() => {
    window.localStorage.setItem(
      "ps4upload.consoles.v1",
      JSON.stringify({ consoles: [{ addr: "192.0.2.10", name: "Living room" }, { addr: "192.0.2.11", name: "Bedroom" }], selected: "192.0.2.10" }),
    );
  });
  const copied: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/users") {
      // The same two accounts on both; Ann's saves go over, and on the other PS4 neither is activated.
      const there = new URL(req.url()).searchParams.get("addr") === "192.0.2.11";
      const user = (slot: number, user_id: number, name: string) => ({ slot, user_id, name, state: { account_id: `00000000000000a${slot}` }, activated: !there });
      return { body: { users: [user(1, there ? 0x10000009 : 0x10c8cf6e, "Ann"), user(2, 0x10000002, "Ben")] } };
    }
    if (path === "/api/ps4/saves/copy-to") {
      copied.push(bodyOf(req));
      return { body: { title_id: "CUSA00002", safety_backup: "/x", transfers: [], users: [], skipped: [] } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  const card = page.getByTestId("saves-copy");
  await expect(card.getByTestId("save-not-activated")).toHaveText(/^Ann · This user isn't activated/);
  await card.getByRole("button", { name: "Copy saves" }).click();
  const ask = page.getByRole("alertdialog", { name: "Copy CUSA00002's saves to Bedroom?" });
  await expect(ask).toContainText("The saves CUSA00002 has on Bedroom now are replaced.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  expect(copied).toEqual([]);
  await card.getByRole("button", { name: "Copy saves" }).click();
  await ask.getByRole("button", { name: "Copy saves" }).click();
  await expect(card.getByText("Copying CUSA00002's saves to Bedroom", { exact: false })).toBeVisible();
  expect(copied).toEqual([{ addr: "192.0.2.10", to: "192.0.2.11", title_id: "CUSA00002" }]);
  expect(errors).toEqual([]);
});

test("a restore is followed to its end even when the person looks elsewhere meanwhile", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let state = "running";
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/saves/restore")
      return { body: { title_id: "CUSA07211", safety_backup: "/kept", transfers: ["t1"], users: [], skipped: [] } };
    if (path === "/api/transfers")
      return { body: { transfers: [{ id: "t1", addr: "192.0.2.10", src: "/b", dest: "/d", state, bytes_done: 1, bytes_total: 2 }] } };
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Restore…" }).first().click();
  await page.getByTestId("versions-other-folder").click();
  const dialog = page.getByRole("dialog", { name: "Restore saves" });
  await dialog.getByRole("textbox").fill("/backups/CUSA07211");
  await dialog.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(page.getByTestId("save-progress")).toBeVisible();
  await page.evaluate(() => (window.location.hash = "#/volumes"));
  await expect(page.getByRole("heading", { level: 1, name: "Volumes" })).toBeVisible();
  await page.waitForTimeout(1500);
  state = "done";
  await page.evaluate(() => (window.location.hash = "#/saves"));
  await expect(page.getByText("Restored. The saves before it are kept in /kept")).toBeVisible();
  await expect(page.getByRole("button", { name: "Back up all" })).toBeEnabled();
  expect(errors).toEqual([]);
});

test("a save says when it changed, and the notice on the PS4 is off until ticked", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let notice = false;
  let sent: Record<string, unknown> | null = null;
  const auto = () => ({ settings: { enabled: true, dir: "", keep: 5, interval_minutes: 60, when_seen: true, consoles: ["192.0.2.10"], notice }, dir: "/b", consoles: [] });
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves")
      return { body: { titles: [{ user: "10c8cf6e", title_id: "CUSA07211", size: 2048, saves: [{ name: "SAVE0", size: 2048, complete: true, mtime: 1765000000 }] }] } };
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/auto") {
      if (req.method() === "POST") {
        sent = bodyOf(req);
        notice = sent.notice === true;
      }
      return { body: auto() };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByText(/Changed .*2025/).first()).toBeVisible();
  const box = page.getByRole("checkbox", { name: "Show a notice on the PS4 when a backup check finishes" });
  await expect(box).not.toBeChecked();
  await box.click();
  await expect(box).toBeChecked();
  expect(sent).toEqual({ notice: true });
  expect(errors).toEqual([]);
});

test("the restore question names the game, the PS4 and whose saves are replaced; a backup of another game is refused in plain words", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 400/);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/restore")
      return { status: 400, body: { error: "this backup holds saves of CUSA00002, not CUSA07211", reason: "wrong_title", code: "wrong_title" } };
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Restore…" }).first().click();
  await page.getByTestId("versions-other-folder").click();
  const dialog = page.getByRole("dialog", { name: "Restore saves" });
  await expect(dialog.getByText("Put this backup's saves back for Game One (CUSA07211) on Living room (192.0.2.10)?")).toBeVisible();
  await expect(dialog.getByTestId("restore-whose")).toHaveText("Whose saves are replaced: user 10c8cf6e. Each one only if the backup has saves for them.");
  await dialog.getByRole("textbox").fill("/backups/CUSA00002/20261208-093000");
  await dialog.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(page.getByText("That folder isn't a backup of this game's saves, so nothing was changed.", { exact: false })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a backup that is only on the server is copied here, and then the restore asks", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let fetched: unknown = null;
  let restored = false;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backups")
      return { body: { dir: "/b", backups: [{ title_id: "CUSA07211", folder: "/b/CUSA07211/20261209-000000-auto", created: "20261209-000000", auto: true, users: ["10c8cf6e"], files: 2, bytes: 10 }] } };
    if (path === "/api/ps4/saves/server")
      return {
        body: {
          configured: true,
          backups: [
            { console: "192.0.2.10", title_id: "CUSA07211", version: "20261209-000000-auto", created: "20261209-000000" },
            { console: "192.0.2.10", title_id: "CUSA07211", version: "20261101-000000-auto", created: "20261101-000000" },
          ],
        },
      };
    if (path === "/api/ps4/saves/server/fetch") {
      fetched = bodyOf(req);
      return { body: { ok: true, folder: "/b/CUSA07211/20261101-000000-auto-from-server", files: 2, bytes: 10 } };
    }
    if (path === "/api/ps4/saves/restore") restored = true;
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Restore…" }).first().click();
  // The one that is here too is not listed twice.
  const server = page.getByTestId("versions-server");
  await expect(server.getByRole("listitem")).toHaveCount(1);
  await server.getByRole("button", { name: "Put back" }).click();
  await expect(page.getByText("/b/CUSA07211/20261101-000000-auto-from-server")).toBeVisible();
  await expect(page.getByRole("button", { name: "Restore", exact: true })).toBeVisible();
  expect(fetched).toEqual({ title_id: "CUSA07211", console: "192.0.2.10", version: "20261101-000000-auto" });
  expect(restored).toBe(false);
  expect(errors).toEqual([]);
});

test("a backup on this computer is named, and deleted only after asking", async ({ page }) => {
  let list = [
    { title_id: "CUSA07211", folder: "/b/CUSA07211/20261209-000000-auto", created: "20261209-000000", auto: true, users: ["10c8cf6e"], files: 2, bytes: 10 } as Record<string, unknown>,
  ];
  const asked: { path: string; body: unknown }[] = [];
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backups") return { body: { dir: "/b", backups: list } };
    if (path === "/api/ps4/saves/server") return { body: { configured: false, backups: [] } };
    if (path === "/api/ps4/saves/backups/name") {
      const body = bodyOf(req) as { name: string };
      asked.push({ path, body });
      list = [{ ...list[0], name: body.name }];
      return { body: { ok: true } };
    }
    if (path === "/api/ps4/saves/backups/delete") {
      asked.push({ path, body: bodyOf(req) });
      list = [];
      return { body: { ok: true } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByRole("button", { name: "Restore…" }).first().click();
  await page.getByRole("button", { name: "Name this backup" }).click();
  await page.getByTestId("prompt-input").fill("Before the boss");
  await page.getByTestId("prompt-ok").click();
  await expect(page.getByText("Before the boss")).toBeVisible();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  const confirm = page.getByRole("alertdialog", { name: "Delete this backup?" });
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByText("Before the boss")).toBeVisible();
  expect(asked).toHaveLength(1);
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await confirm.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("No backups of this game")).toBeVisible();
  const folder = "/b/CUSA07211/20261209-000000-auto";
  expect(asked).toEqual([
    { path: "/api/ps4/saves/backups/name", body: { folder, name: "Before the boss" } },
    { path: "/api/ps4/saves/backups/delete", body: { folder } },
  ]);
  expect(errors).toEqual([]);
});

test("a save goes into another version of the game only after asking", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/409/);
  await seedConsole(page);
  const sent: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/convert") {
      sent.push(bodyOf(req));
      return { status: 409, body: { reason: "no_target_save", error: "no slot" } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  const card = page.getByTestId("saves-convert");
  await card.getByRole("button", { name: "Copy saves" }).click();
  const ask = page.getByRole("alertdialog", { name: "Copy to another version of the game" });
  await expect(ask).toContainText("Replace this user's save of CUSA00002 with their save of Game One (CUSA07211)?");
  expect(sent).toEqual([]);
  await ask.getByRole("button", { name: "Copy saves" }).click();
  await expect(card.getByRole("alert")).toContainText("Start that version once");
  expect(sent).toEqual([{ addr: "192.0.2.10", user: "10c8cf6e", title_id: "CUSA07211", to_title: "CUSA00002" }]);
  expect(errors).toEqual([]);
});

test("the list can be ordered, and stays that way", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/saves" ? SAVES : path === "/api/ps4/games" ? GAMES : undefined));
  await openScreen(page, "/saves", "Save Data");
  const rows = page.locator("li", { has: page.getByRole("button", { name: "Back up", exact: true }) });
  await page.getByLabel("Order").selectOption("size");
  await expect(rows.first()).toContainText("Game One");
  await page.getByLabel("Order").selectOption("name");
  await expect(rows.first()).toContainText("CUSA00002");
  await page.reload();
  await expect(page.getByLabel("Order")).toHaveValue("name");
});

test("the backups here can be seen with no PS4, and not put back", async ({ page }) => {
  await mockEngine(page, (path) =>
    path === "/api/ps4/saves/backups"
      ? { body: { dir: "/b", backups: [{ title_id: "CUSA00002", folder: "/b/CUSA00002/20261208-093000", created: "20261208-093000", users: ["10c8cf6e"], files: 2, bytes: 10 }] } }
      : undefined,
  );
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByText("Backed-up saves (1)")).toBeVisible();
  await page.getByTestId("saves-offline").getByRole("button", { name: "Versions (1)" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("/b/CUSA00002/20261208-093000");
  await expect(dialog.getByRole("button", { name: "Put back" })).toHaveCount(0);
});

test("a backup shows what the game said, a picture and the play time, as plain text", async ({ page }) => {
  const picture = `${"0a".repeat(16)}.jpg`;
  const row = (folder: string, more: object) => ({ title_id: "CUSA00002", folder, created: "20261220-100000", auto: true, users: ["10c8cf6e"], files: 2, bytes: 1, ...more });
  await mockEngine(page, (path) =>
    path === "/api/ps4/saves/backups"
      ? {
          body: {
            dir: "/b",
            backups: [
              row("/b/CUSA00002/two", { moment: { words: "Slot 1 · <i>Old</i> Town", saved_at: 1, play_secs: 5400, picture, screenshot: true } }),
              row("/b/CUSA00002/one", {}),
            ],
          },
        }
      : undefined,
  );
  const asked: string[] = [];
  await page.route("**/api/ps4/saves/backups/picture?*", (route) => {
    asked.push(new URL(route.request().url()).searchParams.get("folder") ?? "");
    return route.fulfill({ contentType: "image/svg+xml", body: '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="9"/>' });
  });
  await openScreen(page, "/saves", "Save Data");
  await page.getByTestId("saves-offline").getByRole("button", { name: "Versions (2)" }).click();
  const list = page.getByRole("dialog", { name: "Backups of CUSA00002" });
  await expect(list.getByTestId("save-moment-words")).toHaveText(["Slot 1 · <i>Old</i> TownPlayed 1h 30m by then (counted by PS4Upload)"]);
  await list.getByRole("button", { name: /^Screenshot from around Dec 20, 2026/ }).click();
  const shown = page.getByRole("dialog", { name: /^Screenshot from around/ });
  await expect(shown.getByRole("img", { name: "Slot 1 · <i>Old</i> Town" })).toBeVisible();
  // Escape closes the picture alone.
  await page.keyboard.press("Escape");
  await expect(shown).toHaveCount(0);
  await expect(list).toBeVisible();
  expect(asked).toContain("/b/CUSA00002/two");
});

test("each backup says which PS4 made it, and another one's is asked about", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const row = (folder: string, more: object) => ({ title_id: "CUSA07211", folder, created: "20261220-100000", auto: true, users: ["10c8cf6e"], files: 2, bytes: 1, ...more });
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backups") {
      return {
        body: {
          dir: "/backups",
          backups: [
            row("/backups/CUSA07211/a", { console: "192.0.2.10", console_id: "aa" }),
            row("/backups/CUSA07211/b", { console: "192.0.2.11", console_id: "bb", console_name: "Bedroom" }),
            // This PS4, before its address changed.
            row("/backups/CUSA07211/c", { console: "192.0.2.12", console_id: "aa" }),
          ],
        },
      };
    }
    // The user those saves go to was never activated.
    if (path === "/api/ps4/users") return { body: { users: [{ slot: 1, user_id: 0x10c8cf6e, name: "Ann", state: { account_id: null }, activated: false }] } };
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  const ask = async (n: number) => {
    await page.getByRole("button", { name: "Restore…" }).first().click();
    const versions = page.getByRole("dialog", { name: "Backups of Game One" });
    await expect(versions.getByTestId("version-from")).toHaveText(["Made on Living room (192.0.2.10)", "Made on Bedroom (192.0.2.11)", "Made on 192.0.2.12"]);
    await versions.getByRole("button", { name: "Put back" }).nth(n).click();
    return page.getByRole("dialog", { name: "Restore saves" });
  };
  const other = await ask(1);
  await expect(other.getByRole("alert")).toContainText("This backup was made on another PS4: Bedroom (192.0.2.11)");
  await expect(other.getByTestId("save-not-activated")).toHaveText(/^Ann · This user isn't activated: the save may show as damaged on the PS4/);
  await other.getByRole("button", { name: "Cancel" }).click();
  for (const n of [0, 2]) {
    const own = await ask(n);
    await expect(own).toContainText("Backup:");
    await expect(own.getByRole("alert")).toHaveCount(0);
    // Their own save, back where it was.
    await expect(own.getByTestId("save-not-activated")).toHaveCount(0);
    await own.getByRole("button", { name: "Cancel" }).click();
  }
  expect(errors).toEqual([]);
});

test("a restore that was cut off is said, with the way to the saves from before", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backups") {
      const safety = "/backups/CUSA07211/before";
      return {
        body: {
          dir: "/backups",
          backups: [{ title_id: "CUSA07211", folder: safety, created: "20261220-100000", auto: false, before_restore: true, console: "192.0.2.10", users: ["10c8cf6e"], files: 2, bytes: 1 }],
          cut_off: [{ title_id: "CUSA07211", user: "10c8cf6e", save: "SAVE0", console: "192.0.2.10", safety_backup: safety, at_ms: 1797760800000, why: "the app stopped" }],
        },
      };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Save Data");
  await expect(page.getByText("A restore was cut off")).toBeVisible();
  const item = page.getByTestId("saves-cut-off").getByRole("listitem");
  await expect(item).toContainText("Game One");
  await expect(item).toContainText("SAVE0");
  await expect(item).toContainText("/backups/CUSA07211/before");
  await item.getByRole("button", { name: "Versions" }).click();
  await page.getByRole("dialog", { name: "Backups of Game One" }).getByRole("button", { name: "Put back" }).click();
  await expect(page.getByRole("dialog", { name: "Restore saves" })).toContainText("/backups/CUSA07211/before");
  expect(errors).toEqual([]);
});
