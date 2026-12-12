// Invite a device, against the made-up engine: a PS4's card gives a QR code and a link, and the
// link opened on another device fills in its Add card. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("a PS4's card invites a device with a code and a link", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/connection", "Connection");
  await page.getByTestId("consoles-invite-open").first().click();
  const sheet = page.getByRole("dialog");
  await expect(sheet.getByTestId("consoles-invite-qr")).toBeVisible();
  await expect(sheet.getByTestId("consoles-invite-link")).toHaveValue(
    `ps4upload://console?n=${encodeURIComponent(TEST_PS4.name).replace(/%20/g, "+")}&h=${TEST_PS4.addr}`,
  );
  expect(errors).toEqual([]);
});

test("an invite link opened in the app fills in Add a PS4", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  const link = "ps4upload://console?n=Den&h=192.0.2.44";
  await openScreen(page, `/connection?invite=${encodeURIComponent(link)}`, "Connection");
  await expect(page.getByTestId("invite-received")).toContainText("Den");
  await expect(page.getByLabel("PS4 IP address")).toHaveValue("192.0.2.44");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("region", { name: "Your PS4s" }).getByText("192.0.2.44", { exact: true })).toBeVisible();
  await expect(page.getByTestId("invite-received")).toHaveCount(0);
  expect(errors).toEqual([]);
});
