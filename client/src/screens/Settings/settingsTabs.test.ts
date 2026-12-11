import { describe, expect, it } from "vitest";
import { settingsConsole, settingsPlace } from "./settingsTabs";

const at = (q: string, hash = "") => settingsPlace(new URLSearchParams(q), hash);

describe("settings addresses", () => {
  it("opens App, or This PS4", () => {
    expect(at("")).toEqual({ tab: "app", anchor: null });
    expect(at("tab=nope")).toEqual({ tab: "app", anchor: null });
    expect(at("tab=ps4&console=192.0.2.10")).toEqual({ tab: "ps4", anchor: null });
    expect(at("", "#tailscale")).toEqual({ tab: "app", anchor: "tailscale" });
    expect(at("tab=ps4", "#remove")).toEqual({ tab: "ps4", anchor: "remove" });
  });

  it("finds what the older tabs held", () => {
    expect(at("tab=app")).toEqual({ tab: "app", anchor: "updates" });
    expect(at("tab=sidebar").anchor).toBe("sidebar");
    expect(at("tab=messages").anchor).toBe("group-notifications");
    expect(at("tab=backup").anchor).toBe("group-data");
    expect(at("tab=experimental").anchor).toBe("group-experimental");
    expect(at("tab=ps4", "#tailscale")).toEqual({ tab: "app", anchor: "tailscale" });
  });

  it("shows the PS4 the address names, else the selected one, else the first", () => {
    const [a, b] = [{ addr: "a" }, { addr: "b" }];
    expect(settingsConsole("b", [a, b], "a")).toBe(b);
    expect(settingsConsole("gone", [a, b], "b")).toBe(b);
    expect(settingsConsole(null, [a, b], null)).toBe(a);
    expect(settingsConsole("a", [], "a")).toBeNull();
  });
});
