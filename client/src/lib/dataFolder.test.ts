import { describe, expect, it } from "vitest";
import { dataFolderText, type DataFolderProblem } from "./dataFolder";

const tr = (_k: string, vars: Record<string, string | number> | undefined, fallback: string) =>
  fallback.replace(/\{(\w+)\}/g, (_m, k: string) => String(vars?.[k] ?? ""));
const p = (o: Partial<DataFolderProblem>): DataFolderProblem => ({ dir: "/data", owner: "1000:1000", user: "65532:65532", error: "denied", command: null, restart: false, ...o });

describe("the data folder's trouble in words", () => {
  it("names the folder, whose it is and who the engine is", () => {
    const t = dataFolderText(p({ command: "docker run …" }), tr);
    expect(t.body).toBe("The folder /data belongs to user 1000:1000, but PS4Upload runs as 65532:65532.");
    expect(t.todo).toContain("Run this on the server");
  });
  it("read-only is about the mount, not about the owner", () => {
    const t = dataFolderText(p({ read_only: true }), tr);
    expect(t.body).toContain("read-only");
    expect(t.todo).not.toContain("write access");
  });
  it("repaired meanwhile: only a restart", () => {
    const t = dataFolderText(p({ restart: true }), tr);
    expect([t.body, t.todo]).toEqual(["", "The folder can be written now. Restart PS4Upload."]);
  });
});
