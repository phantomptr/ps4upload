import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import { EngineError, type Volume } from "../../api/engine";
import { driveRows } from "../../lib/drives";
import type { Translator } from "../../state/lang";
import { GameLocations } from "./GameLocations";
import { drivesToAsk, driveWords, findPlaces } from "./whereStored";

const ID = "CUSA00001";
const vol = (path: string, driveName?: string): Volume => ({ path, fs: "ufs", total: 10, free: 5, writable: true, driveName });
const file = (name: string, size = 5) => ({ name, kind: "file" as const, size });
const dir = (name: string) => ({ name, kind: "dir" as const, size: 0 });
const missing = () => new EngineError("http", "no such folder", 404);

/** A PS4 with these folders, and the ones it was asked for. */
function ps4(folders: Record<string, ReturnType<typeof file | typeof dir>[]>, broken?: string) {
  const asked: string[] = [];
  const list = async (path: string) => {
    asked.push(path);
    if (path === broken) throw new EngineError("unreachable", "gone");
    if (!folders[path]) throw missing();
    return folders[path];
  };
  return { asked, list };
}

describe("findPlaces", () => {
  it("finds the package, the update and the add-ons where they really are", async () => {
    const { list } = ps4({
      [`/mnt/ext1/user/app/${ID}`]: [file("app.json"), file("app.pkg")],
      [`/user/patch/${ID}`]: [file("patch.pkg")],
      [`/user/addcont/${ID}`]: [dir("DLCONE0000000000"), dir("DLCTWO0000000000")],
    });
    expect((await findPlaces(list, ID, ["", "/mnt/ext1"], true)).map((p) => [p.what, p.path, p.folder])).toEqual([
      ["game", `/mnt/ext1/user/app/${ID}/app.pkg`, `/mnt/ext1/user/app/${ID}`],
      ["update", `/user/patch/${ID}/patch.pkg`, `/user/patch/${ID}`],
      ["addon", `/user/addcont/${ID}`, `/user/addcont/${ID}`],
    ]);
  });

  it("asks only the drives there are, and for add-ons only when the PS4 lists some", async () => {
    const { asked, list } = ps4({ [`/user/app/${ID}`]: [file("app.pkg")] });
    await findPlaces(list, ID, [""], false);
    expect(asked).toEqual([`/user/app/${ID}`, `/user/patch/${ID}`]);
  });

  it("names no place for an empty folder or an empty file", async () => {
    const { list } = ps4({ [`/user/app/${ID}`]: [file("app.pkg", 0)], [`/user/patch/${ID}`]: [], [`/user/addcont/${ID}`]: [] });
    expect(await findPlaces(list, ID, [""], true)).toEqual([]);
  });

  it("stops asking a PS4 that no longer answers, and keeps what it said", async () => {
    const { asked, list } = ps4({ [`/user/app/${ID}`]: [file("app.pkg")] }, `/user/patch/${ID}`);
    expect((await findPlaces(list, ID, [""], true)).map((p) => p.what)).toEqual(["game"]);
    expect(asked).toHaveLength(2);
  });
});

it("looks on the extended storage that is there, or on both when it can't be told", () => {
  expect(drivesToAsk(driveRows([vol("/user"), vol("/mnt/ext1"), vol("/mnt/usb0")]), false)).toEqual(["", "/mnt/ext1"]);
  expect(drivesToAsk(driveRows([vol("/user")]), false)).toEqual([""]);
  expect(drivesToAsk(driveRows([vol("/user")]), true)).toEqual(["", "/mnt/ext0", "/mnt/ext1"]);
  expect(drivesToAsk(null, false)).toEqual(["", "/mnt/ext0", "/mnt/ext1"]);
});

it("names the drive, by the person's own name when it has one", () => {
  const tr = ((key: string, p?: Record<string, string>) => `${key} ${p?.n ?? ""}`.trim()) as unknown as Translator;
  const drives = driveRows([vol("/user"), vol("/mnt/ext0", "Games")]);
  expect(driveWords(tr, `/user/app/${ID}/app.pkg`, drives)).toBe("storage_internal");
  expect(driveWords(tr, `/mnt/ext0/user/app/${ID}/app.pkg`, drives)).toBe("Games (/mnt/ext0)");
  expect(driveWords(tr, `/mnt/ext1/user/app/${ID}/app.pkg`, null)).toBe("storage_extended 2");
});

describe("GameLocations", () => {
  const show = (props: Parameters<typeof GameLocations>[0]) =>
    renderToStaticMarkup(
      <MemoryRouter>
        <GameLocations {...props} />
      </MemoryRouter>,
    );
  const path = `/user/app/${ID}/app.pkg`;
  it("shows each place with Copy path and Show in Files", () => {
    const html = show({ done: true, drives: null, places: [{ what: "game", path, folder: `/user/app/${ID}` }] });
    expect(html).toContain("Internal storage");
    expect(html).toContain(path);
    expect(html).toContain(`aria-label="Copy path: ${path}"`);
    expect(html).toContain(`aria-label="Show in Files: ${path}"`);
    expect(html).not.toContain("find out where");
  });
  it("says so when the game's own place was not found, and nothing before the PS4 answered", () => {
    const update = { what: "update" as const, path: `/user/patch/${ID}/patch.pkg`, folder: `/user/patch/${ID}` };
    expect(show({ done: true, drives: null, places: [update] })).toContain("find out where the installed game is stored");
    expect(show({ done: false, drives: null, places: [] })).toBe("");
  });
});
