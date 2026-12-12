import { describe, expect, it } from "vitest";
import { hintToShow, type LinkHistory } from "./linkHistory";

const history = (hint: LinkHistory["hint"]): LinkHistory => ({ events: [], link: null, hint, up: true });
const hint = { kind: "keeps_dropping" as const, drops: 3, since_ms: 1000, last_ms: 5000 };

describe("the keeps-dropping hint", () => {
  it("shows the engine's hint until this episode is dismissed", () => {
    expect(hintToShow(history(hint), {})).toEqual(hint);
    expect(hintToShow(history(hint), { dismissedSince: 1000 })).toBeNull();
    // A new episode shows again.
    expect(hintToShow(history({ ...hint, since_ms: 9000 }), { dismissedSince: 1000 })?.since_ms).toBe(9000);
  });

  it("says nothing without a hint, in rest mode, or for a kind it does not know", () => {
    expect(hintToShow(null, {})).toBeNull();
    expect(hintToShow(history(null), {})).toBeNull();
    expect(hintToShow(history(hint), { resting: true })).toBeNull();
    expect(hintToShow(history({ ...hint, kind: "other" as never }), {})).toBeNull();
  });
});
