import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import en from "../../i18n/locales/en";

// The English words, so the test reads what a person sees.
vi.mock("../../state/lang", () => ({
  useTr: () => (key: string) => (en as Record<string, string>)[key] ?? key,
}));

const { MinionGuide } = await import("./MinionSettings");

const URL = "http://192.168.1.10:19310/minion";
// The markup with its escaped apostrophes put back, to compare with the English words.
const html = (p: Partial<Parameters<typeof MinionGuide>[0]> = {}): string =>
  renderToStaticMarkup(<MinionGuide address={URL} on appFile={null} {...p} />).replace(/&#x27;/g, "'");

describe("How to open Minion on your PS4 (Settings › Minion)", () => {
  it("walks through the browser, the address, a bookmark and the app", () => {
    const h = html({ app: <div data-testid="the-app" /> });
    expect(h).toContain("How to open Minion on your PS4");
    // Four steps, in order: on, the browser, typing the address, a bookmark.
    const steps = [...h.matchAll(/<li>(.*?)<\/li>/g)].map((m) => m[1]);
    expect(steps).toHaveLength(4);
    expect(steps[1]).toContain("Library › Internet Browser");
    // Seen on a PS4 Pro: the address bar is reached with the pointer and ✕; R2 is the keyboard's
    // Go key; △ opens the search box instead, so it is never named.
    expect(steps[2]).toContain("address bar");
    expect(steps[2]).toContain("✕");
    expect(steps[2]).toContain("R2");
    expect(h).not.toContain("△");
    expect(steps[3]).toContain("OPTIONS");
    expect(steps[3]).toContain("Add Bookmark");
    // The address, big and with a Copy button.
    expect(h).toContain(`data-testid="minion-url"`);
    expect(h).toContain(URL);
    expect(h).toMatch(/data-testid="minion-url"[^>]*class="[^"]*text-xl|class="[^"]*text-xl[^"]*"[^>]*data-testid="minion-url"/);
    expect(h).toContain(`data-testid="minion-url-copy"`);
    expect(h).toContain(">Copy<");
    // The app and the firewall.
    expect(h).toContain("PS4Upload Minion app");
    expect(h).toContain(`data-testid="the-app"`);
    expect(h).toContain("firewall");
  });

  it("shows no address while Minion is off or the address is not known", () => {
    for (const h of [html({ on: false }), html({ address: null })]) {
      expect(h).toContain("How to open Minion on your PS4");
      expect(h).not.toContain(`data-testid="minion-url"`);
      expect(h).toContain(en.minion_settings_url_wait);
    }
  });

  it("says whether the PS4Upload Minion app has the address", () => {
    expect(html({ appFile: { state: "written" } })).toContain(en.minion_settings_app_file_ok);
    const failed = html({ appFile: { state: "failed", error: "unreachable" } });
    expect(failed).toContain(en.minion_settings_app_file_failed);
    expect(failed).toContain('role="status"');
    for (const appFile of [null, { state: "pending" as const }, { state: "removed" as const }]) {
      expect(html({ appFile })).not.toContain(`data-testid="minion-app-file"`);
    }
    // Off: nothing about the app's address.
    expect(html({ on: false, appFile: { state: "failed" } })).not.toContain(`data-testid="minion-app-file"`);
  });
});
