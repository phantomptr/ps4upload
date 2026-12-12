// Workshop in a real browser, against the made-up engine (fixtures/engine.ts): a package or a game
// folder is made of a game, several wait in the queue, and a package's files are looked through.
// No engine runs and nothing is written.
import { expect, test } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const inspection = (source: string) => ({
  source,
  kind: "game",
  title: "Game One",
  title_id: "CUSA07211",
  version: "01.00",
  package: true,
  files: 4,
  bytes: 100,
  estimate: 120,
  can_build: true,
  output_dir: "/games",
  name: "one",
  output: "/games/made.pkg",
  output_exists: false,
  can_folder: true,
  folder_output: "/games/CUSA07211-app",
  folder_exists: false,
  free: 1e12,
  needed: 200,
  room: true,
});
const build = (id: string, source: string, make: string, state = "done") => ({
  id,
  state,
  make,
  stage: "write",
  progress: state === "done" ? 1 : 0.5,
  bytes: 100,
  source,
  output: make === "folder" ? "/games/CUSA07211-app" : `${source}.made.pkg`,
  started_ms: 1,
  elapsed_ms: 2,
  size: 100,
});

test("a package is written out as a game folder", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let made: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/fpkg/inspect") return { body: inspection("/games/one.pkg") };
    if (path === "/api/fpkg/build") {
      made = bodyOf(req);
      return { status: 202, body: build("b1", "/games/one.pkg", "folder") };
    }
    if (path === "/api/fpkg/builds/b1") return { body: build("b1", "/games/one.pkg", "folder") };
    return undefined;
  });
  await page.goto("/#/workshop?source=%2Fgames%2Fone.pkg");
  await expect(page.getByText("It will be saved as /games/made.pkg")).toBeVisible();
  await page.getByTestId("make-choice").getByRole("radio", { name: "A game folder" }).click();
  await expect(page.getByText("It will be saved as /games/CUSA07211-app")).toBeVisible();
  await page.getByRole("button", { name: "Convert to folder" }).click();
  await expect(page.getByText("Done: /games/CUSA07211-app", { exact: false })).toBeVisible();
  expect(made).toMatchObject({ source: "/games/one.pkg", make: "folder" });
  expect(errors).toEqual([]);
});

test("games wait in the queue, are kept, and are made one after another", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const made: string[] = [];
  await mockEngine(page, (path, req) => {
    const of = (id: string) => build(id, `/games/${id}.pkg`, "pkg");
    if (path === "/api/fpkg/inspect") return { body: inspection(String(bodyOf(req).source)) };
    if (path === "/api/fpkg/build") {
      const id = String(bodyOf(req).source).replace(/^.*\/|\.pkg$/g, "");
      made.push(id);
      return { status: 202, body: { ...of(id), state: "running" } };
    }
    const m = /^\/api\/fpkg\/builds\/(\w+)$/.exec(path);
    return m ? { body: of(m[1]) } : undefined;
  });
  for (const id of ["one", "two"]) {
    await page.goto(`/#/workshop?source=${encodeURIComponent(`/games/${id}.pkg`)}`);
    await expect(page.getByText("It will be saved as", { exact: false })).toBeVisible();
    await page.getByRole("button", { name: "Add this game to the queue" }).click();
    await expect(page.getByTestId("workshop-queue").getByText(`${id}.pkg`, { exact: true })).toBeVisible();
  }
  // Twice is once.
  await page.getByRole("button", { name: "Add this game to the queue" }).click();
  await expect(page.getByText("This game is already in the queue.")).toBeVisible();
  await page.reload();
  const queue = page.getByTestId("workshop-queue");
  await expect(queue.getByRole("listitem")).toHaveCount(2);
  await queue.getByRole("listitem").nth(1).getByRole("button", { name: "Move up" }).click();
  expect(made).toEqual([]);
  await page.getByTestId("cq-start").click();
  await expect.poll(() => made).toEqual(["two", "one"]);
  await expect(queue.getByText("Done", { exact: false })).toHaveCount(2);
  expect(errors).toEqual([]);
});

test("Look Inside walks through a package's folders and finds a file", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) =>
    path === "/api/fpkg/files"
      ? { body: { files: [{ path: "eboot.bin", size: 5 }, { path: "sce_sys/param.sfo", size: 1 }, { path: "sce_sys/trophy/trophy00.trp", size: 2 }], count: 3, bytes: 8 } }
      : undefined,
  );
  await openScreen(page, "/workshop?view=inside&source=%2Fgames%2Fone.pkg", "Workshop");
  const inside = page.getByTestId("look-inside");
  await expect(inside.getByText("eboot.bin")).toBeVisible();
  await inside.getByRole("button", { name: /^sce_sys/ }).click();
  await expect(inside.getByText("param.sfo", { exact: true })).toBeVisible();
  await expect(inside.getByText("eboot.bin")).toHaveCount(0);
  await inside.getByRole("searchbox").fill("trp");
  await expect(inside.getByText("sce_sys/trophy/trophy00.trp")).toBeVisible();
  // Back to making, with the package picked.
  // Look Inside has a field of the same name: wait for it to go before reading the maker's.
  await inside.getByRole("button", { name: "Back" }).click();
  await expect(inside).toHaveCount(0);
  await expect(page.getByLabel("Game folder or package")).toHaveValue("/games/one.pkg");
  expect(errors).toEqual([]);
});

test("a game folder goes straight to a saved server, and an unchecked package is checked", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let made: Record<string, unknown> | null = null;
  let checked: Record<string, unknown> | null = null;
  const done = { ...build("b2", "/games/one.pkg", "folder"), server: "nas", output: "/games/CUSA07211-app" };
  await mockEngine(page, (path, req) => {
    if (path === "/api/fpkg/inspect") return { body: inspection("/games/one.pkg") };
    if (path === "/api/sources") return { body: { sources: [{ id: "nas", name: "NAS", protocol: "smb", host: "nas", port: 445 }] } };
    if (path === "/api/fpkg/unchecked")
      return { body: { packages: checked ? [] : [{ path: "/games/old.pkg.partial", bytes: 2048, output: "/games/old.pkg" }] } };
    if (path === "/api/fpkg/unchecked/finish") {
      checked = bodyOf(req);
      return { status: 202, body: build("b3", "/games/old.pkg.partial", "pkg") };
    }
    if (path === "/api/fpkg/builds/b3") return { body: build("b3", "/games/old.pkg.partial", "pkg") };
    if (path === "/api/fpkg/build") {
      made = bodyOf(req);
      return { status: 202, body: done };
    }
    if (path === "/api/fpkg/builds/b2") return { body: done };
    return undefined;
  });
  await page.goto("/#/workshop?source=%2Fgames%2Fone.pkg");
  // A package written in full whose check stopped: checked, not made again.
  await expect(page.getByTestId("unchecked-package")).toBeVisible();
  await page.getByRole("button", { name: "Check and finish" }).click();
  await expect.poll(() => checked).toEqual({ path: "/games/old.pkg.partial" });
  await expect(page.getByTestId("unchecked-package")).toHaveCount(0);

  await page.getByTestId("make-choice").getByRole("radio", { name: "A game folder" }).click();
  await page.getByTestId("save-to-select").selectOption("server");
  await page.getByTestId("server-dest-server").selectOption("nas");
  await page.getByTestId("server-dest-dir").fill("/games");
  await expect(page.getByTestId("server-dest-path")).toContainText("NAS › /games/CUSA07211-app");
  await page.getByRole("button", { name: "Convert to folder" }).click();
  await expect(page.getByText("Written to the server: /games/CUSA07211-app", { exact: false })).toBeVisible();
  expect(made).toMatchObject({ make: "folder", destination: { kind: "server", source_id: "nas", dir: "/games" } });
  expect(errors).toEqual([]);
});
