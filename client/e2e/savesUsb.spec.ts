// Saves › USB drive, "all" at once: "Backed up" is said when the files are on the drive, not when
// the copies have been started (a drive pulled out on that line had part of the saves).
import { expect, test } from "@playwright/test";
import { mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

const save = (id: string) => ({ title_id: id, user: "10000001", size: 2048, saves: [{ name: "SAVEDATA00", size: 2048, complete: true }] });
const transfer = (id: string, state: string) => ({ id, addr: "192.0.2.10", src: `/x/${id}`, dest: `/mnt/usb0/${id}`, state, bytes_done: 1, bytes_total: 2 });

test("all saves to USB: done once the uploads are, with who was left out", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let state = "running";
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return { body: { titles: [save("CUSA00001"), save("CUSA00002")] } };
    if (path === "/api/ps4/saves/usb") return { body: { drives: [{ usb: "/mnt/usb0", titles: [] }] } };
    if (path === "/api/ps4/saves/usb/export") {
      const id = (req.postDataJSON() as { title_id: string }).title_id;
      return { body: { ok: true, transfers: [id], skipped: id === "CUSA00002" ? [{ user: "10000002", why: "no account" }] : [] } };
    }
    if (path === "/api/transfers") return { body: { transfers: [transfer("CUSA00001", "done"), transfer("CUSA00002", state)] } };
    return undefined;
  });
  await page.goto("/#/saves");
  const usb = page.getByTestId("saves-usb");
  await usb.getByRole("button", { name: "Back up all to USB" }).click();
  await expect(usb.getByText("Copying to USB: 1/2 done. Keep the drive plugged in.")).toBeVisible();
  await expect(usb.getByText("Backed up", { exact: false })).toHaveCount(0);
  state = "done";
  await expect(usb.getByText("Backed up 2/2 to USB Users without an account ID were left out: 1.")).toBeVisible();
  expect(errors).toEqual([]);
});
