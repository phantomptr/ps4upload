import { describe, expect, it } from "vitest";
import { afterRestart } from "./rows";

describe("who starts the helper after the PS4 restarts", () => {
  it("is the PS4 when nexHEN starts it", () => {
    expect(afterRestart({ atBoot: true, tauri: false, bringUp: false })).toBe("itself");
    expect(afterRestart({ atBoot: true, tauri: true, bringUp: true })).toBe("itself");
  });
  it("is the app only where that was switched on, and never a browser", () => {
    expect(afterRestart({ atBoot: false, tauri: true, bringUp: true })).toBe("app");
    expect(afterRestart({ atBoot: false, tauri: false, bringUp: true })).toBe("you");
    expect(afterRestart({ atBoot: false, tauri: true, bringUp: false })).toBe("you");
  });
});
