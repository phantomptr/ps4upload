import { describe, expect, it } from "vitest";
import { nextStep, setupSteps, type SetupInput } from "./rpSetup";

const all: SetupInput = {
  helperUp: true,
  foregroundSlot: 1,
  activated: true,
  signedIn: true,
  rpEnabledByHand: true,
  paired: true,
};

describe("rpSetup", () => {
  it("ticks every step when everything is read as done", () => {
    const steps = setupSteps(all);
    expect(steps.map((x) => x.id)).toEqual(["helper", "user", "activated", "signed_in", "rp_enabled", "paired", "play"]);
    expect(steps.every((x) => x.state === "done")).toBe(true);
    expect(nextStep(steps)).toBeNull();
  });

  it("does not guess what the helper cannot read", () => {
    const steps = setupSteps({ ...all, helperUp: false });
    expect(steps.find((x) => x.id === "helper")?.state).toBe("todo");
    expect(steps.find((x) => x.id === "activated")?.state).toBe("unknown");
    expect(steps.find((x) => x.id === "play")?.state).toBe("todo");
    expect(nextStep(steps)?.id).toBe("helper");
  });

  it("points at the first step left, and the hand-ticked one stays manual", () => {
    const steps = setupSteps({ ...all, signedIn: false, rpEnabledByHand: false });
    expect(nextStep(steps)?.id).toBe("signed_in");
    expect(steps.find((x) => x.id === "rp_enabled")).toMatchObject({ state: "todo", manual: true });
    expect(setupSteps({ ...all, foregroundSlot: 0 }).find((x) => x.id === "user")?.state).toBe("todo");
  });
});
