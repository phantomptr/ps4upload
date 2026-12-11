import { beforeEach, describe, expect, it } from "vitest";

import { JUST_BACK_MS, noteConsoleLights, refusalContext, resetRpRefusals } from "./rpRefusals";

const A = { addr: "192.168.1.5", name: "Living room" };
const B = { addr: "192.168.1.6", name: "Bedroom" };
const T0 = 1_000_000_000;

beforeEach(() => resetRpRefusals());

describe("what a refused start says first", () => {
  it("the helper not running on the console Play is set to", () => {
    expect(refusalContext(A.addr, [A], { [A.addr]: { light: "idle" } }, T0)).toEqual({ helperDown: true, justBack: false, answering: null });
  });

  it("not the helper while the console does not answer, nor while nothing is known", () => {
    expect(refusalContext(A.addr, [A], { [A.addr]: { light: "down" } }, T0).helperDown).toBe(false);
    expect(refusalContext(A.addr, [A], {}, T0).helperDown).toBe(false);
  });

  it("a console that did not answer a few minutes ago and answers now", () => {
    noteConsoleLights({ [A.addr]: { light: "down" } }, T0);
    const now = { [A.addr]: { light: "up" as const } };
    expect(refusalContext(A.addr, [A], now, T0 + 60_000).justBack).toBe(true);
    expect(refusalContext(A.addr, [A], now, T0 + JUST_BACK_MS + 1000).justBack).toBe(false);
    // Still not answering: not "just back".
    expect(refusalContext(A.addr, [A], { [A.addr]: { light: "down" } }, T0 + 60_000).justBack).toBe(false);
  });

  it("another saved console that answers, only when this one does not", () => {
    const lights = { [A.addr]: { light: "down" as const }, [B.addr]: { light: "up" as const } };
    expect(refusalContext(A.addr, [A, B], lights, T0).answering).toBe(B);
    expect(refusalContext(B.addr, [A, B], lights, T0).answering).toBeNull();
    expect(refusalContext(A.addr, [A], lights, T0).answering).toBeNull();
  });
});
