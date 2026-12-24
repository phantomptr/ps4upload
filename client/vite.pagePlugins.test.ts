import { describe, expect, it } from "vitest";
import { looksBehind } from "./vite.pagePlugins";

describe("built scripts for an older Safari", () => {
  it("names the files with a pattern that looks behind", () => {
    const bundle = {
      "a.js": { type: "chunk", code: "const r=new RegExp(`(?<=${x})(?=y)`)" },
      "b.js": { type: "chunk", code: "s.replace(/(?<!a)b/g,'')" },
      // A named group and a look ahead are old enough.
      "c.js": { type: "chunk", code: "/(?<year>\\d+)(?=x)(?!z)/" },
      "d.css": { type: "asset" },
    };
    expect(looksBehind(bundle)).toEqual(["a.js", "b.js"]);
  });
});
