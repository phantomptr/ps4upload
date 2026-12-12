import { describe, expect, it } from "vitest";
import { engineUrlIsValid, normalizeEngineUrl } from "./engineUrl";

describe("the Engine URL setting", () => {
  it("fills in what a typed address leaves out", () => {
    expect(normalizeEngineUrl("192.168.1.10")).toBe("http://192.168.1.10:19310");
    expect(normalizeEngineUrl(" nas.local:8080/ ")).toBe("http://nas.local:8080");
    expect(normalizeEngineUrl("https://home.example/ps4/")).toBe("https://home.example/ps4");
    expect(normalizeEngineUrl("fd00::5")).toBe("http://[fd00::5]:19310");
    expect(normalizeEngineUrl("")).toBe("");
  });

  it("takes an empty field (this device's own) or an http(s) address", () => {
    expect(engineUrlIsValid("")).toBe(true);
    expect(engineUrlIsValid("192.168.1.10")).toBe(true);
    expect(engineUrlIsValid("ftp://192.168.1.10")).toBe(false);
    expect(engineUrlIsValid("http://")).toBe(false);
  });
});
