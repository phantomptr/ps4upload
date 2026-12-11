import { describe, expect, it } from "vitest";
import type { InstallRun } from "../api/engine";
import { historyRows } from "./InstallHistory";

const run = (id: string, state: InstallRun["state"], phase: string) => ({ id, state, phase }) as InstallRun;

describe("the install history", () => {
  it("shows an install that is being checked, and not one still on the list above", () => {
    const runs = [run("a", "running", "install"), run("b", "running", "verify"), run("c", "done", "verify"), run("d", "failed", "deliver")];
    expect(historyRows(runs).map((r) => r.id)).toEqual(["b", "c", "d"]);
  });
});
