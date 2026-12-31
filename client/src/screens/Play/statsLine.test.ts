import { describe, expect, it } from "vitest";

import type { StreamStats } from "../../lib/remotePlayStream";
import { statsLineValues } from "./StreamPanel";

describe("the stats line", () => {
  it("shows what arrives, and beside it what the PS4 aims for once it said so", () => {
    const stats: StreamStats = { fps: 30, mbps: 4.46, decodeMs: 3.04, codec: "avc1", lossPct: 0, rebuilt: 0, lost: 0, audioMs: 35, underruns: 0, rttMs: 2 };
    expect(statsLineValues(stats)).toMatchObject({ mbps: "4.5", ms: "3.0", codec: "H.264" });
    expect(statsLineValues({ ...stats, ps4Mbps: 14.54 }).mbps).toBe("4.5 / 14.5");
  });
});
