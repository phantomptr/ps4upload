import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("../state/lang", () => ({
  useTr: () => (_key: string, _vars?: unknown, fallback?: string) => fallback ?? _key,
}));

import { JoinChooser, choiceNeeded } from "./JoinChooser";

const chooser = (canWatch: boolean) => renderToStaticMarkup(<JoinChooser canWatch={canWatch} onChoose={() => {}} />);

describe("How do you want to play?", () => {
  it("offers this browser, then the friend's own console", () => {
    const html = chooser(false);
    expect(html).toContain("How do you want to play?");
    const at = (id: string) => html.indexOf(`data-testid="${id}"`);
    expect(at("open-in-browser")).toBeGreaterThan(0);
    expect(at("open-in-browser")).toBeLessThan(at("choose-console"));
    expect(html).toContain("Play in this browser");
    expect(html).toContain("Play on my PS4 / PS5");
    // The PS4Upload app has no link of its own to open.
    expect(html).not.toContain('data-testid="open-in-app"');
    expect(html).not.toContain('data-testid="choose-watch"');
  });

  it("offers Watch only for a room that takes viewers", () => {
    expect(chooser(true)).toContain('data-testid="choose-watch"');
  });

  describe("when it shows", () => {
    afterEach(() => vi.unstubAllGlobals());
    const storage = (m: Record<string, string>) => ({ getItem: (k: string) => m[k] ?? null, setItem: () => {}, removeItem: () => {} });

    it("first, unless this tab already went on in the browser or this device remembers the browser", () => {
      vi.stubGlobal("window", { localStorage: storage({}) });
      vi.stubGlobal("sessionStorage", storage({}));
      expect(choiceNeeded()).toBe(true);
      vi.stubGlobal("sessionStorage", storage({ "ps4upload.openIn.tab": "browser" }));
      expect(choiceNeeded()).toBe(false);
      vi.stubGlobal("sessionStorage", storage({}));
      vi.stubGlobal("window", { localStorage: storage({ "ps4upload.openIn": "browser" }) });
      expect(choiceNeeded()).toBe(false);
    });
  });
});
