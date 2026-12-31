// The helper as a file (Payloads › Send) and in GoldHEN's own folder, against the made-up engine. No
// engine runs and no PS4 is contacted.
import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("Payloads saves the helper as one .bin file, or as the .elf", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path, req) =>
    path === "/api/payloads/helper-file" ? { body: { kind: new URL(req.url()).searchParams.get("kind") } } : undefined,
  );
  await openScreen(page, "/payloads?tab=send", "Payloads");
  const card = page.getByTestId("helper-files");
  await expect(card).toContainText("Not tested on a PS4 yet");
  for (const kind of ["bin", "elf"]) {
    const saved = page.waitForEvent("download");
    await card.getByRole("button", { name: `Save ps4upload-helper.${kind}` }).click();
    const file = await saved;
    expect(file.suggestedFilename()).toBe(`ps4upload-helper.${kind}`);
    expect(JSON.parse(readFileSync(await file.path(), "utf8"))).toEqual({ kind });
  }
  expect(errors).toEqual([]);
});

test("After a restart: the helper is put where GoldHEN starts it from, and says what to press there", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(
    ([addr]) => localStorage.setItem("ps4upload.payloads.v1", JSON.stringify({ recent: [], ports: {}, helperPorts: {}, said: { [addr]: { runs: "goldhen" } } })),
    [TEST_PS4.addr],
  );
  let there = false;
  const asked: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path !== "/api/ps4/goldhen/helper") return undefined;
    if (req.method() === "POST") {
      asked.push(bodyOf(req));
      there = true;
    }
    return { body: { on: there, path: "/data/payloads/ps4upload-helper.bin" } };
  });
  await openScreen(page, "/connection", "Consoles");
  await page.getByTestId("consoles-restart-row").getByRole("button").first().click();
  const box = page.getByTestId("goldhen-helper");
  await expect(box).toContainText("Add to AutoRun queue");
  await expect(box.getByRole("status")).toHaveCount(0);
  await box.getByRole("button", { name: "Put the helper in /data/payloads" }).click();
  await expect(box.getByRole("status")).toContainText("ps4upload-helper.bin is on the PS4");
  expect(asked).toEqual([{ addr: TEST_PS4.addr }]);
  expect(errors).toEqual([]);
});
