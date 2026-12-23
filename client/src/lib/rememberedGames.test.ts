import { beforeEach, describe, expect, it, vi } from "vitest";

import { parseGame, type Game } from "../api/engine";
import { rememberedGames, rememberGames } from "./rememberedGames";

const game = (id: string) => parseGame({ title_id: id, name: `Game ${id}`, version: "01.02", kind: "game", size: 5, location: "extended" }) as Game;

describe("the games a PS4 had when it last answered", () => {
  beforeEach(() => {
    const kept = new Map<string, string>();
    vi.stubGlobal("window", { localStorage: { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) } });
  });

  it("come back as they were, each PS4's own", () => {
    rememberGames("192.0.2.10", [game("CUSA00001")], 5);
    rememberGames("192.0.2.11", [game("CUSA00002")], 6);
    expect(rememberedGames("192.0.2.10")).toEqual({ at: 5, games: [game("CUSA00001")] });
    expect(rememberedGames("192.0.2.99")).toBeNull();
    // Read and empty: nothing to show from before.
    rememberGames("192.0.2.10", [], 7);
    expect(rememberedGames("192.0.2.10")).toBeNull();
  });

  it("are kept for the consoles seen last only", () => {
    for (let i = 0; i < 9; i++) rememberGames(`192.0.2.${i}`, [game("CUSA00001")], i);
    expect(rememberedGames("192.0.2.0")).toBeNull();
    expect(rememberedGames("192.0.2.8")).not.toBeNull();
  });
});
