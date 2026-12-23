import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("../state/lang", () => ({
  useTr: () => (_key: string, _vars?: unknown, fallback?: string) => fallback ?? _key,
}));

import { JoinFlow } from "./JoinFlow";
import { JoinOtherWays, joinedHere, opensInApp } from "./JoinOtherWays";

const at = (html: string, id: string) => html.indexOf(`data-testid="${id}"`);

describe("the page an invite link opens", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("starts with the name and Join: one screen, the browser first, other ways after", () => {
    vi.stubGlobal("location", { href: "https://ps4upload.phantomptr.com/join/#room=abc", origin: "https://ps4upload.phantomptr.com" });
    const html = renderToStaticMarkup(<JoinFlow url="wss://hub.example/ws" invite="k" host="Sam" />);
    expect(at(html, "join-name")).toBeGreaterThan(0);
    expect(at(html, "join-name")).toBeLessThan(at(html, "join-go"));
    expect(at(html, "join-go")).toBeLessThan(at(html, "open-in-app"));
    expect(at(html, "open-in-app")).toBeLessThan(at(html, "choose-console"));
    expect(html).not.toContain("How do you want to play?");
  });

  it("a code typed on the host's own page is no link: nothing to open elsewhere", () => {
    const html = renderToStaticMarkup(<JoinFlow url="ws://192.0.2.5/ws" invite={null} host="Sam" />);
    expect(html).toContain('data-testid="join-go"');
    expect(html).not.toContain('data-testid="join-other-ways"');
  });

  it("no app is offered in a car's browser, which has none", () => {
    vi.stubGlobal("navigator", { userAgent: "Mozilla/5.0 (X11; GNU/Linux) Chrome/120 Safari/537.36 Tesla/2026.2" });
    const html = renderToStaticMarkup(<JoinOtherWays appLink="ps4upload://join?link=x" onConsole={() => {}} />);
    expect(html).not.toContain('data-testid="open-in-app"');
    expect(html).toContain('data-testid="choose-console"');
  });

  it("a remembered app goes there first, until someone joins in this browser", () => {
    const kept = new Map<string, string>([["ps4upload.openIn", "app"]]);
    const tab = new Map<string, string>();
    const storage = (m: Map<string, string>) => ({ getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) });
    vi.stubGlobal("window", { localStorage: storage(kept) });
    vi.stubGlobal("sessionStorage", storage(tab));
    expect(opensInApp()).toBe(true);
    // A reload of a tab that went on in the browser.
    tab.set("ps4upload.openIn.tab", "browser");
    expect(opensInApp()).toBe(false);
    tab.clear();
    joinedHere();
    expect(opensInApp()).toBe(false);
  });
});
