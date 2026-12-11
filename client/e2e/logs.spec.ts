// Activity & Logs › Logs in a real browser, against the made-up engine (fixtures/engine.ts): the
// engine's log and its level filter, the helper's logs (there, missing, helper not running) and a
// failure. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

const LINES = {
  body: {
    lines: [
      { ts: 1765000000000, level: "info", source: "engine", message: "listening on 127.0.0.1:19310" },
      { ts: 1765000001000, level: "warn", source: "transfer", message: "slow link" },
      { ts: 1765000002000, level: "error", source: "install", message: "install refused" },
    ],
  },
};

test("the engine's log lists its lines, and Show keeps only the errors", async ({ page }) => {
  const { errors } = watchErrors(page);
  const asked = await mockEngine(page, (path) => (path === "/api/logs/recent" ? LINES : undefined));
  await page.goto("/#/logs");
  await expect(page.getByRole("tab", { name: "App", exact: true })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("listening on 127.0.0.1:19310", { exact: false })).toBeVisible();
  await expect(page.getByText("slow link", { exact: false })).toBeVisible();
  await page.getByRole("combobox", { name: "Show" }).selectOption("error");
  await expect(page.getByText("install refused", { exact: false })).toBeVisible();
  await expect(page.getByText("slow link", { exact: false })).toHaveCount(0);
  expect(asked).toContain("/api/logs/recent");
  expect(errors).toEqual([]);
});

test("an empty engine log says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => (path === "/api/logs/recent" ? { body: { lines: [] } } : undefined));
  await page.goto("/#/logs");
  await expect(page.getByText("Nothing here yet.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("an engine log that can't be read is shown in plain words", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await mockEngine(page, (path) => (path === "/api/logs/recent" ? INTERNAL : undefined));
  await page.goto("/#/logs");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT }).first()).toBeVisible();
  expect(errors).toEqual([]);
});

test("the helper's start log shows its file, size and text", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let file = "";
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/logs") {
      file = new URL(req.url()).searchParams.get("file") ?? "";
      return { body: { path: "/data/ps4upload/startup.log", size: 2048, text: "helper started on 9130\n", truncated: true } };
    }
    return undefined;
  });
  await page.goto("/#/logs");
  await page.getByRole("tab", { name: "Helper start" }).click();
  await expect(page.getByText("helper started on 9130")).toBeVisible();
  await expect(page.getByText("/data/ps4upload/startup.log")).toBeVisible();
  await expect(page.getByText("only the end is shown", { exact: false })).toBeVisible();
  expect(file).toBe("startup");
  expect(errors).toEqual([]);
});

test("a helper log not on the PS4 yet, and a helper that isn't running, are each said plainly", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of (404|502)/);
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    if (path !== "/api/ps4/logs") return undefined;
    const file = new URL(req.url()).searchParams.get("file");
    return file === "stderr"
      ? { status: 404, body: { error: "no such file", reason: "not_found" } }
      : { status: 502, body: { error: "nothing answers on 9130", reason: "helper_not_running" } };
  });
  await page.goto("/#/logs");
  await page.getByRole("tab", { name: "Helper messages" }).click();
  await expect(page.getByText("This log isn't on the PS4 yet.")).toBeVisible();
  await page.getByRole("tab", { name: "Transfer history" }).click();
  await expect(page.getByText("The helper isn't running on this PS4, so its logs can't be read.")).toBeVisible();
  await expect(page.getByRole("main").getByRole("link", { name: "Open Connection" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("the PS4's logs ask for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/#/logs");
  await page.getByRole("tab", { name: "Kernel" }).click();
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});
