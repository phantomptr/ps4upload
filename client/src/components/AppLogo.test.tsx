// @ts-expect-error -- the app tsconfig has no node types; Vitest runs this under Node.
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { AppLogo } from "./AppLogo";

describe("the app's logo", () => {
  it("is part of the page, so there is nothing to load", () => {
    expect(renderToStaticMarkup(<AppLogo />)).toContain('src="data:image/png;base64,');
  });

  it("is the picture of the tab's icon", () => {
    const read = (p: string) => readFileSync(new URL(p, import.meta.url));
    expect(read("../assets/logo.png").equals(read("../../public/logo-square.png"))).toBe(true);
  });
});
