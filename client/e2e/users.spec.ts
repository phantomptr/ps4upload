// Users in a real browser, against the made-up engine (fixtures/engine.ts): the PS4's local
// users, offline activation with a chosen account ID, and Undo from an account backup. No engine
// runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import {
  FAILED_500,
  INTERNAL,
  INTERNAL_TEXT,
  bodyOf,
  mockEngine,
  openScreen,
  seedConsole,
  watchErrors,
} from "./fixtures/engine";

const TWO_USERS = {
  body: {
    ok: true,
    users: [
      { slot: 1, user_id: 268435457, name: "Player", state: { account_id: null, np_env: null, login_flag: null }, activated: false },
      { slot: 2, user_id: 268435458, name: "Robin", state: { account_id: "00000000000000aa", np_env: "np", login_flag: 6 }, activated: true },
    ],
  },
};

test("Users asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/accounts", "Accounts");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("each user shows its slot, and only a user not activated offers Activate", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) => (path === "/api/ps4/users" ? TWO_USERS : undefined));
  await openScreen(page, "/accounts", "Accounts");
  await expect(page.getByText("Slot 1", { exact: true })).toBeVisible();
  await expect(page.getByText(/^Slot 2 · 00000000000000aa/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Activate offline: Player" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Activate offline: Robin" })).toHaveCount(0);
  await expect(page.getByText("Activated", { exact: true }).first()).toBeVisible();
  const before = asked.filter((p) => p === "/api/ps4/users").length;
  await page.getByRole("button", { name: "Refresh" }).first().click();
  await expect.poll(() => asked.filter((p) => p === "/api/ps4/users").length).toBeGreaterThan(before);
  expect(errors).toEqual([]);
});

test("activation takes a chosen account ID and refuses one that isn't 16 hex digits", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/users/activate") {
      sent = bodyOf(req);
      return { body: { ok: true, slot: 1, before: {}, after: { account_id: "1122334455667788", np_env: "np", login_flag: 6 }, backup: "b.json" } };
    }
    return undefined;
  });
  await openScreen(page, "/accounts", "Accounts");
  await page.getByRole("button", { name: "Activate offline: Player" }).click();
  const dialog = page.getByRole("dialog", { name: "Activate Player offline?" });
  const id = dialog.getByRole("textbox", { name: "Account ID (16 hex digits)" });
  await id.fill("not-hex");
  await expect(id).toHaveAttribute("aria-invalid", "true");
  await expect(dialog.getByRole("button", { name: "Activate offline" })).toBeDisabled();
  await id.fill("1122334455667788");
  await dialog.getByRole("button", { name: "Activate offline" }).click();
  await expect(page.getByText("Player is activated with account ID 1122334455667788.", { exact: false })).toBeVisible();
  expect(sent).toMatchObject({ addr: "192.0.2.10", slot: 1, account_id: "1122334455667788", user_id: 268435457 });
  expect(errors).toEqual([]);
});

test("Cancel in the activation question changes nothing", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/accounts", "Accounts");
  await page.getByRole("button", { name: "Activate offline: Player" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(asked).not.toContain("/api/ps4/users/activate");
  expect(errors).toEqual([]);
});

test("an account backup is listed, and Undo puts it back after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let restored: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/users/backups")
      return {
        body: {
          backups: [
            { name: "1765000000000-slot1.json", slot: 1, user: "Player", taken_unix_ms: 1765000000000, account_id_written: "0123456789abcdef", before: { account_id: null } },
          ],
        },
      };
    if (path === "/api/ps4/users/restore") {
      restored = bodyOf(req);
      return { body: { ok: true } };
    }
    return undefined;
  });
  await openScreen(page, "/accounts", "Accounts");
  await expect(page.getByText("Account backups")).toBeVisible();
  await expect(page.getByText("— → 0123456789abcdef")).toBeVisible();
  await page.getByRole("button", { name: "Undo" }).click();
  const dialog = page.getByRole("dialog", { name: "Put the old account settings back?" });
  await dialog.getByRole("button", { name: "Undo" }).click();
  await expect(page.getByText("The old account settings are back.")).toBeVisible();
  expect(restored).toMatchObject({ addr: "192.0.2.10", backup: "1765000000000-slot1.json" });
  expect(errors).toEqual([]);
});

test("no local users: the list says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/users" ? { body: { ok: true, users: [] } } : undefined));
  await openScreen(page, "/accounts", "Accounts");
  await expect(page.getByText("No local users were found.")).toBeVisible();
  await expect(page.getByText("Switch User › New User", { exact: false })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a failed list is shown in plain words and retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/users" && fail ? INTERNAL : undefined));
  await openScreen(page, "/accounts", "Accounts");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT }).first()).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).first().click();
  await expect(page.getByRole("button", { name: "Activate offline: Player" })).toBeVisible();
  expect(errors).toEqual([]);
});
