// Payloads › On the PS4 › All processes and ports in a real browser, against the made-up engine (fixtures/engine.ts): the filter, the
// system processes, a stop that was not needed or failed, and the ports. No engine runs and no
// PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

/** The part with every process and the ports: the running payloads above it are the same list's. */
const list = (page: Page) => page.getByTestId("payloads-processes");

test("Processes asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("the filter finds a process by title ID, and says what it hides", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  await expect(list(page).getByText("eboot.bin", { exact: true })).toBeVisible();
  await list(page).getByRole("textbox", { name: "Filter by name, title ID or process number" }).fill("CUSA07211");
  await expect(list(page).getByText("eboot.bin", { exact: true })).toBeVisible();
  await expect(list(page).getByText("ps4upload.elf", { exact: true })).toHaveCount(0);
  await expect(list(page).getByText(/more hidden by the filter\.$/)).toBeVisible();
  await list(page).getByRole("textbox", { name: "Filter by name, title ID or process number" }).fill("nothing-like-this");
  await expect(list(page).getByText("Nothing matches.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("system processes show when asked for, and can't be stopped", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  await expect(list(page).getByText("SceShellUI", { exact: true })).toHaveCount(0);
  await list(page).getByRole("checkbox", { name: /^Show system processes/ }).check();
  await expect(list(page).getByText("SceShellUI", { exact: true })).toBeVisible();
  await expect(list(page).getByRole("button", { name: "Stop SceShellUI" })).toHaveCount(0);
  await expect(list(page).getByRole("button", { name: "Stop ps4upload.elf" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("Cancel in the stop question stops nothing", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  await list(page).getByRole("button", { name: "Stop eboot.bin" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Stop eboot.bin?" });
  await expect(dialog.getByText("process 80 · CUSA07211")).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  expect(asked).not.toContain("/api/ps4/process/kill");
  expect(errors).toEqual([]);
});

test("a game that already ended is said so, and the stop names the process", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 404/);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/process/kill") {
      sent = bodyOf(req);
      return { status: 404, body: { error: "no such process", reason: "not_found" } };
    }
    return undefined;
  });
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  await list(page).getByRole("button", { name: "Stop eboot.bin" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Stop", exact: true }).click();
  await expect(list(page).getByText("eboot.bin had already ended.")).toBeVisible();
  expect(sent).toMatchObject({ addr: "192.0.2.10", pid: 80 });
  expect(errors).toEqual([]);
});

test("a stop that failed is shown in plain words", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/process/kill" ? INTERNAL : undefined));
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  await list(page).getByRole("button", { name: "Stop eboot.bin" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Stop", exact: true }).click();
  await expect(list(page).getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  // The list stays.
  await expect(list(page).getByText("eboot.bin", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a list that could not be read is shown in plain words", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/process/list" ? INTERNAL : undefined));
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  await expect(list(page).getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  expect(errors).toEqual([]);
});

test("no port in use: the scan says so, with the ports it checked", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/net/ports" ? { body: { ports: [], checked: [21, 9021], complete: true, elapsed_ms: 10 } } : undefined,
  );
  await openScreen(page, "/payloads?tab=ps4&open=processes", "Payloads");
  await list(page).getByRole("button", { name: "Find ports in use" }).click();
  await expect(list(page).getByText("No port is in use.")).toBeVisible();
  await expect(list(page).getByText("21, 9021", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});
