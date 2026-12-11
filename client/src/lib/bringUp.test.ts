import { describe, expect, it } from "vitest";
import { autoAction, FEW_TRIES, FRESH, onLight, SETTLE_MS, TRY_LATER_MS, TRY_MS } from "./bringUp";

const on = { autoBringUp: true, reconnect: true };
const idle = onLight(FRESH, "idle", 1000);

describe("bringing a PS4 up by itself", () => {
  it("waits for the PS4 to settle, and for someone to have turned it on", () => {
    expect(autoAction(FRESH, on, 1e9)).toBeNull();
    expect(autoAction(idle, on, 1000 + SETTLE_MS - 1)).toBeNull();
    expect(autoAction(idle, on, 1000 + SETTLE_MS)).toBe("bring-up");
    expect(autoAction(idle, { autoBringUp: false, reconnect: true }, 1e9)).toBeNull();
    // Seen again and again, the wait is not started over.
    expect(onLight(idle, "idle", 50_000)).toEqual(idle);
  });

  it("sends the helper alone where it stopped with the PS4 still on", () => {
    const lost = onLight(onLight(idle, "up", 2000), "idle", 3000);
    expect(autoAction(lost, on, 3000 + SETTLE_MS)).toBe("helper");
    expect(autoAction(lost, { autoBringUp: true, reconnect: false }, 1e9)).toBeNull();
    // Away in between: the PS4 started again, or rested.
    const back = onLight(onLight(lost, "down", 4000), "idle", 5000);
    expect(autoAction(back, on, 1e9)).toBe("bring-up");
    expect(autoAction(back, { autoBringUp: false, reconnect: true }, 1e9)).toBe("helper");
  });

  it("never after the person stopped it, until the PS4 was away", () => {
    const held = { ...idle, heldOff: true };
    expect(autoAction(held, on, 1e9)).toBeNull();
    expect(autoAction(onLight(onLight(held, "down", 1), "idle", 2), on, 1e9)).toBe("bring-up");
  });

  it("delivers once for each start, and tries less often as time goes", () => {
    expect(autoAction({ ...idle, delivered: true }, on, 1e9)).toBeNull();
    const at = 1_000_000;
    const tried = { ...idle, tries: 1, lastTry: at };
    expect(autoAction(tried, on, at + TRY_MS - 1)).toBeNull();
    expect(autoAction(tried, on, at + TRY_MS)).toBe("bring-up");
    const many = { ...idle, tries: FEW_TRIES, lastTry: at };
    expect(autoAction(many, on, at + TRY_LATER_MS - 1)).toBeNull();
    expect(autoAction(many, on, at + TRY_LATER_MS)).toBe("bring-up");
  });
});
