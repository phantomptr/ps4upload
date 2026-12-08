import { describe, expect, it } from "vitest";
import { EngineError, availableCheats, searchCheatRepos } from "./engine";
import { explainError } from "../lib/errorText";

const answer = (body: unknown) => async () => new Response(JSON.stringify(body), { status: 200 });

describe("cheat repositories", () => {
  it("reads the files for each installed game", async () => {
    const r = await availableCheats("192.0.2.10", {
      fetchImpl: answer({
        games: [
          {
            title_id: "CUSA07211",
            name: "Game",
            version: "01.03",
            entries: [{ filename: "CUSA07211_01.03.json", repo_id: "goldhen", game_version: "01.03", matches: true }, { nope: 1 }],
          },
        ],
        failed: ["henmix: rate limited"],
      }),
    });
    expect(r.games[0].entries).toHaveLength(1);
    expect(r.games[0].entries[0]).toMatchObject({ repoId: "goldhen", matches: true, format: "json" });
    expect(r.failed).toEqual(["henmix: rate limited"]);
  });

  it("a search, and no repository reachable in plain words", async () => {
    const r = await searchCheatRepos("cusa", { fetchImpl: answer({ entries: [{ filename: "CUSA1_01.00.shn", format: "shn" }], truncated: true }) });
    expect(r.entries[0].format).toBe("shn");
    expect(r.truncated).toBe(true);
    expect(explainError(new EngineError("http", "x", 502, "repos_unreachable")).key).toBe("err_repos_unreachable");
  });
});
