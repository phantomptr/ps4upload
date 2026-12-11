// Shell (Diagnostics) in a real browser, against the made-up engine (fixtures/engine.ts): a
// command and its output, `cd` carried to the next one, and the refusal another computer gets.
// No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("a command runs where the one before left off, and its output shows", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked: { cmd: unknown; cwd: unknown }[] = [];
  await mockEngine(page, (path, req) => {
    if (path !== "/api/ps4/shell/run") return undefined;
    const b = bodyOf(req);
    asked.push({ cmd: b.cmd, cwd: b.cwd });
    const cwd = b.cmd === "cd /data" ? "/data" : b.cwd;
    return { body: { ok: true, exit_code: 0, timed_out: false, stdout: b.cmd === "ls" ? "d            0  pkg\n" : "", cwd, truncated: false } };
  });
  await openScreen(page, "/shell", "Shell");
  const input = page.getByTestId("shell-input");
  await input.fill("cd /data && ls");
  await input.press("Enter");
  await expect(page.getByTestId("shell-output")).toContainText("pkg");
  await expect(page.getByText("/data $")).toBeVisible();
  expect(asked).toEqual([
    { cmd: "cd /data", cwd: "/" },
    { cmd: "ls", cwd: "/data" },
  ]);
  // The up arrow brings it back.
  await input.press("ArrowUp");
  await expect(input).toHaveValue("cd /data && ls");
  expect(errors).toEqual([]);
});

test("another computer is told only this one can", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 403/);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/shell/run"
      ? { status: 403, body: { error: "only this computer", reason: "local_only", code: "local_only" } }
      : undefined,
  );
  await openScreen(page, "/shell", "Shell");
  await page.getByTestId("shell-input").fill("ls");
  await page.getByTestId("shell-input").press("Enter");
  await expect(page.getByRole("alert")).toContainText("Only the computer PS4Upload runs on can do this.");
  expect(errors).toEqual([]);
});
