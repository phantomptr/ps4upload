// The engine's English is for the details line: what it has a reason for is said in the app's
// language first.
import { expect, test } from "@playwright/test";
import { mockEngine, seedConsole } from "./fixtures/engine";

test("Shared Folders: a server that refuses the sign-in, in German", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("ps4upload.lang", "de"));
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/sources")
      return { body: { sources: [{ id: "nas", name: "NAS", protocol: "smb", host: "192.0.2.20", port: 445, share: "games", username: "me" }] } };
    if (/^\/api\/sources\/.*test$/.test(path)) return { body: { ok: false, error: "Sign-in failed for me", reason: "source_auth" } };
    return undefined;
  });
  await page.goto("/#/shared-folders");
  const said = page.getByRole("alert").filter({ hasText: "Der Server hat die Anmeldung nicht akzeptiert." });
  await page.getByRole("button", { name: /^(Testen|Prüfen)/ }).first().click();
  await expect(said).toBeVisible();
  await expect(said).toContainText("Sign-in failed for me");
});
