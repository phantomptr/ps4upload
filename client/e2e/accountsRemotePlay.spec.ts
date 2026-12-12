// Accounts › Remote Play in a real browser, against the made-up engine (fixtures/engine.ts): the
// status box (paired or not, the account ID as base64 and number) and pairing with the number the
// PS4 shows. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

// 0x7e1d2c3b4a596877 (made up).
const B64 = "d2hZSjssHX4=";
const NUMBER = "9087468256265594999";

const READINESS = { body: { ok: true, foreground: 268435457, slot: 1, account_id: B64, slots: [{ slot: 1, user_id: 268435457 }] } };

test("the card shows the pairing and the signed-in user's account ID, and pairs with the PS4's number", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let paired = false;
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/rp/readiness") return READINESS;
    if (path === "/api/ps4/rp/status") {
      return { body: paired ? { registered: true, nickname: "PS4-123", session: "idle", users: [] } : { registered: false, session: "idle" } };
    }
    if (path === "/api/ps4/rp/regist") {
      sent = bodyOf(req);
      paired = true;
      return { body: { ok: true, nickname: "PS4-123", mac: "aa:bb:cc:dd:ee:ff" } };
    }
    return undefined;
  });
  await openScreen(page, "/accounts", "Accounts");
  const card = page.getByTestId("accounts-remote-play");
  await expect(card.getByRole("heading", { name: "Remote Play" })).toBeVisible();
  await expect(card.getByText("A PS4 can't make the number for you; it shows it in its settings.")).toBeVisible();
  await expect(card.getByTestId("users-play-setup")).toBeVisible();
  await expect(card.getByRole("button", { name: /Generate PIN|Request PIN/ })).toHaveCount(0);

  await expect(card.getByTestId("rp-card-state")).toHaveText("Not paired");
  await expect(card.getByTestId("rp-card-b64")).toHaveText(B64);
  await expect(card.getByTestId("rp-card-number")).toHaveText(NUMBER);

  // The account field is filled in from the PS4; the number is typed from its Add Device screen.
  await expect(card.getByTestId("pin-pair-account")).toHaveValue("0x7e1d2c3b4a596877");
  await card.getByTestId("pin-pair-pin").fill("1234 5678");
  await card.getByTestId("pin-pair-go").click();
  await expect(card.getByTestId("pin-pair-done")).toBeVisible();
  expect(sent).toMatchObject({ addr: "192.0.2.10", pin: "12345678", account_id: B64 });
  await expect(card.getByTestId("rp-card-state")).toHaveText("Paired");
  await expect(card.getByText("PS4-123")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a typed account ID is the one the pairing uses", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/rp/readiness") return READINESS;
    if (path === "/api/ps4/rp/regist") {
      sent = bodyOf(req);
      return { body: { ok: true, nickname: "PS4-123", mac: "aa:bb:cc:dd:ee:ff" } };
    }
    return undefined;
  });
  await openScreen(page, "/accounts", "Accounts");
  const card = page.getByTestId("accounts-remote-play");
  await expect(card.getByTestId("pin-pair-account")).toHaveValue("0x7e1d2c3b4a596877");
  await card.getByTestId("pin-pair-account").fill("1234605616436508552");
  await card.getByTestId("pin-pair-pin").fill("87654321");
  await card.getByTestId("pin-pair-go").click();
  await expect(card.getByTestId("pin-pair-done")).toBeVisible();
  expect(sent).toMatchObject({ pin: "87654321", account_id: "iHdmVUQzIhE=" });
  expect(errors).toEqual([]);
});

test("a user with no account ID is told how to get one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/accounts", "Accounts");
  const card = page.getByTestId("accounts-remote-play");
  await expect(card.getByTestId("rp-card-no-account")).toContainText("Sign in to PlayStation Network (offline)");
  await expect(card.getByTestId("rp-card-b64")).toHaveCount(0);
  expect(errors).toEqual([]);
});
