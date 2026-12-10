import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import Thanks from "./Thanks";

describe("the wall of thanks", () => {
  it("is not there while the list is empty", () => {
    const html = renderToStaticMarkup(<Thanks list={{ names: [], anonymous: 3 }} />);
    expect(html).not.toContain("thanks-names");
    expect(html).toContain('id="thanks-support"');
  });

  it("shows the names, and how many chose none", () => {
    const html = renderToStaticMarkup(<Thanks list={{ names: ["Robin", "Sam"], anonymous: 3 }} />);
    expect(html).toContain("Robin");
    expect(html).toContain("2 supporters · +3 anonymous");
  });
});
