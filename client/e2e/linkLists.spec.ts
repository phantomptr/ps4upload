// Lists of download links in a real browser, against a made-up engine: nothing is downloaded.
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const LIST = {
  id: "list-1",
  console: "192.0.2.10",
  added_at_ms: 1_800_000_000_000,
  install: true,
  keep: false,
  folder: "/data/link-lists/list-1",
  has_files: true,
  state: "running",
  active: true,
  code: "",
  links: [
    { id: "a", name: "Game One.part1.rar", status: "done", written: 5e9, total: 5e9, error: "", code: "", deleted: false },
    { id: "b", name: "Game One.part2.rar", status: "running", written: 2e9, total: 5e9, error: "", code: "", deleted: false },
    { id: "c", name: "", status: "waiting", written: 0, total: 0, error: "", code: "", deleted: false },
  ],
  units: [
    {
      id: "u",
      name: "Update.zip",
      status: "running",
      stage: "install",
      done_bytes: 0,
      total_bytes: 0,
      error: "",
      code: "",
      packages: [{ name: "u.pkg", title: "Game One", title_id: "CUSA00001", kind: "update", version: "01.02", size: 1e9, status: "running", message: "", code: "", ps4_code: "", warned: [] }],
    },
  ],
};

test("links are pasted, a wrong line is named, and the list can be followed, given its password and removed", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let lists: unknown[] = [];
  const sent: { path: string; body: Record<string, unknown> }[] = [];
  await mockEngine(page, (path, req) => {
    if (!path.startsWith("/api/archive-links")) return undefined;
    if (req.method() === "POST") {
      const body = JSON.parse(req.postData() ?? "{}") as Record<string, unknown>;
      sent.push({ path, body });
      if (path.endsWith("/remove")) lists = [];
      else if (path.endsWith("/password")) lists = [LIST];
      else if (path === "/api/archive-links") lists = [LIST];
      return { body: lists[0] ?? { removed: true } };
    }
    return { body: { lists } };
  });
  await openScreen(page, "/send", "Upload & Install");
  const card = page.getByTestId("link-lists");
  await card.scrollIntoViewIfNeeded();
  const box = card.getByLabel("Links, one per line");
  await box.fill("https://example.test/one.part1.rar\nnot a link");
  await card.getByRole("button", { name: "Start downloading" }).click();
  await expect(card.getByText("Line 2 isn't a web link", { exact: false })).toBeVisible();
  expect(sent).toEqual([]);

  await box.fill("https://example.test/one.part1.rar\n\nhttps://example.test/one.part2.rar\nhttps://example.test/three");
  await card.getByRole("button", { name: "Start downloading" }).click();
  await expect(card.getByText("Game One.part2.rar")).toBeVisible();
  await expect(box).toHaveValue("");
  expect(sent[0].body.links).toHaveLength(3);
  if (process.env.SHOTS) await page.getByTestId("link-lists").screenshot({ path: `${process.env.SHOTS}/links.png` });

  // An archive that wants its password.
  lists = [{ ...LIST, state: "needs_password", active: false, units: [{ ...LIST.units[0], status: "needs_password", code: "archive_password_required", packages: [] }] }];
  await expect(card.locator('input[type="password"]')).toBeVisible({ timeout: 15_000 });
  await card.locator('input[type="password"]').fill("secret-word");
  await card.getByRole("button", { name: "Continue" }).click();
  expect(sent[1]).toEqual({ path: "/api/archive-links/list-1/password", body: { password: "secret-word" } });

  // Deleting the files asks first and names the folder.
  lists = [{ ...LIST, state: "failed", active: false, links: [{ ...LIST.links[1], status: "failed", code: "link_gone", error: "gone" }], units: [] }];
  await expect(card.getByRole("button", { name: "Remove and delete files" })).toBeVisible({ timeout: 15_000 });
  await card.getByRole("button", { name: "Remove and delete files" }).click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText(LIST.folder);
  expect(sent).toHaveLength(2);
  await ask.getByRole("button", { name: "Remove and delete files" }).click();
  await expect(card.getByTestId("link-list")).toHaveCount(0);
  expect(sent[2]).toEqual({ path: "/api/archive-links/list-1/remove", body: { files: true } });
  expect(errors).toEqual([]);
});
