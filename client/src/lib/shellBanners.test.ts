import { describe, expect, it } from "vitest";
import { ENGINE_MISSES_TO_DOWN, ENGINE_STARTUP_GRACE_MS, engineVerdict, type EngineView } from "./shellBanners";

const v = (over: Partial<Parameters<typeof engineVerdict>[0]> & { before: EngineView }) =>
  engineVerdict({ up: false, everUp: false, misses: 1, sinceOpenMs: 0, ...over });

describe("engineVerdict", () => {
  it("an answer is up, whatever came before", () => {
    expect(v({ up: true, before: "down", misses: 0 })).toBe("up");
  });

  it("a miss during the first 35 s, before any answer, is starting, not down", () => {
    expect(v({ before: "checking", misses: 5, sinceOpenMs: ENGINE_STARTUP_GRACE_MS - 1 })).toBe("starting");
    expect(v({ before: "starting", misses: 9, sinceOpenMs: ENGINE_STARTUP_GRACE_MS })).toBe("down");
  });

  it("after it answered once, one miss keeps what was shown; the second in a row is down", () => {
    expect(ENGINE_MISSES_TO_DOWN).toBe(2);
    expect(v({ before: "up", everUp: true, misses: 1, sinceOpenMs: 1000 })).toBe("up");
    expect(v({ before: "up", everUp: true, misses: 2, sinceOpenMs: 1000 })).toBe("down");
  });

  it("once down, a miss stays down", () => {
    expect(v({ before: "down", everUp: true, misses: 1, sinceOpenMs: 99_000 })).toBe("down");
  });

  it("a first miss after the start time is not down yet", () => {
    expect(v({ before: "checking", misses: 1, sinceOpenMs: 99_000 })).toBe("starting");
    expect(v({ before: "starting", misses: 2, sinceOpenMs: 99_000 })).toBe("down");
  });
});
