import { beforeEach, expect, it, vi } from "vitest";
import { installWindowStub } from "../test-utils/storage";

const KEY = "ps4upload.games.hidden.v1";

/** The store reads storage at module load: seed, then re-import. */
async function fresh() {
  vi.resetModules();
  return (await import("./hiddenGames")).useHiddenGamesStore;
}

beforeEach(() => {
  installWindowStub();
});

it("hides by title ID whatever its case, each once, and remembers it", async () => {
  const s = (await fresh()).getState;
  s().toggle("cusa00001");
  s().setHidden(["CUSA00001", "cusa00002", ""], true);
  expect(s().hidden).toEqual(["CUSA00001", "CUSA00002"]);

  const again = (await fresh()).getState;
  expect(again().hidden).toEqual(["CUSA00001", "CUSA00002"]);
  again().toggle("Cusa00001");
  again().setHidden(["CUSA00002"], false);
  expect(again().hidden).toEqual([]);
});

it("reads a damaged or hand-edited list as what it can", async () => {
  const storage = installWindowStub();
  storage.setItem(KEY, "not json");
  expect((await fresh()).getState().hidden).toEqual([]);
  storage.setItem(KEY, JSON.stringify(["cusa1", 7, "", "CUSA1", null]));
  expect((await fresh()).getState().hidden).toEqual(["CUSA1"]);
});
