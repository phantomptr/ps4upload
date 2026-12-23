import { describe, expect, it } from "vitest";
import { CONSOLE_ACCENTS, consoleAccents } from "./consoleAccent";

const LIST = ["192.168.1.50", "192.168.1.58", "192.168.1.51", "ps4.local"];

describe("a PS4's colour", () => {
  it("goes with the PS4, whatever its place in the list", () => {
    expect(consoleAccents([...LIST].reverse())).toEqual(consoleAccents(LIST));
  });

  it("is its own while there are colours left, also where two addresses ask for the same one", () => {
    // .50 and .58 both start at the same colour.
    expect(new Set(Object.values(consoleAccents(LIST))).size).toBe(LIST.length);
    const eight = Array.from({ length: 8 }, (_, i) => `10.0.0.${i * 8}`);
    expect(new Set(Object.values(consoleAccents(eight))).size).toBe(8);
  });

  it("starts over after the last colour", () => {
    const many = Array.from({ length: 20 }, (_, i) => `10.0.0.${i + 1}`);
    const got = consoleAccents(many);
    expect(Object.keys(got)).toHaveLength(20);
    for (const c of Object.values(got)) expect(CONSOLE_ACCENTS).toContain(c);
  });

  it("does not mind a port", () => {
    expect(consoleAccents(["10.0.0.5:9130"])).toEqual(consoleAccents(["10.0.0.5"]));
  });
});
