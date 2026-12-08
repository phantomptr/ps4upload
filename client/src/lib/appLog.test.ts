import { beforeEach, describe, expect, it } from "vitest";
import { request } from "../api/engine";
import { MAX_LINES, appLog, appLogForReport, clearAppLog, recentAppLog } from "./appLog";

describe("app log", () => {
  beforeEach(() => clearAppLog());

  it("keeps the newest MAX_LINES", () => {
    for (let i = 0; i < MAX_LINES + 5; i++) appLog("info", `line ${i}`, i);
    const lines = recentAppLog();
    expect(lines).toHaveLength(MAX_LINES);
    expect(lines[0].message).toBe("line 5");
  });

  it("records failed engine calls and reports JSON lines", async () => {
    const fetchImpl = async () => new Response('{"error":"no","reason":"busy"}', { status: 503 });
    await request("/api/x", { fetchImpl }).catch(() => undefined);
    const lines = appLogForReport().map((l) => JSON.parse(l) as { level: string; message: string });
    expect(lines).toHaveLength(1);
    expect(lines[0].level).toBe("error");
    expect(lines[0].message).toContain("GET /api/x");
    expect(lines[0].message).toContain("[busy]");
  });
});
