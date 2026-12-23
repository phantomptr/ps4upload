import { describe, expect, it } from "vitest";
import { gameOfWork, workName } from "./gameOfWork";

const games = [
  { titleId: "CUSA90001", name: "Copper Canyon" },
  { titleId: "CUSA90002", name: "Copper Canyon II" },
  { titleId: "CUSA90003", name: "Go" },
];
const of = (...texts: Array<string | null | undefined>) => gameOfWork(texts, games)?.titleId ?? null;

describe("the game a job is about", () => {
  it("goes by the title ID wherever it stands", () => {
    expect(of("Update", "/data/games/cusa90002-app/eboot.bin")).toBe("CUSA90002");
    expect(of("EP0001-CUSA90003_00-X.pkg")).toBe("CUSA90003");
    // Not installed yet: the ID is enough for its picture, and no name is made up.
    expect(gameOfWork(["CUSA12345.pkg"], games)).toEqual({ titleId: "CUSA12345", name: "" });
  });

  it("goes by the name, without the file's ending and brackets", () => {
    expect(of("Copper Canyon.pkg")).toBe("CUSA90001");
    expect(of("Copper_Canyon (update 01.02).pkg.001")).toBe("CUSA90001");
    expect(of(null, "/mnt/usb0/Copper Canyon.pkg")).toBe("CUSA90001");
  });

  it("takes the longest name that fits, so a sequel is not its first part", () => {
    expect(of("Copper Canyon II update.pkg")).toBe("CUSA90002");
  });

  it("does not guess", () => {
    expect(of("Copper.pkg")).toBeNull();
    expect(of("go karts.zip")).toBeNull();
    expect(of("Go.pkg")).toBe("CUSA90003");
    expect(of(undefined, "")).toBeNull();
  });

  it("reads a Windows path too", () => {
    expect(workName("D:\\Games\\Copper Canyon [PS4].pkg")).toBe("copper canyon");
  });
});
