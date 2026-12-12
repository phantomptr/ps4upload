import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import en from "../../i18n/locales/en";
import type { MinionSettings, Ps4Minion } from "../../state/minion";

// The English words, so the test reads what a person sees.
vi.mock("../../state/lang", () => {
  const words = en as Record<string, string>;
  const tr = (key: string, vars?: Record<string, string | number>) =>
    (words[key] ?? key).replace(/\{(\w+)\}/g, (m, k: string) => (vars && k in vars ? String(vars[k]) : m));
  return { useTr: () => tr, useLangStore: () => "en" };
});

const { ComputerMinionView, MinionGuide, Ps4MinionView } = await import("./MinionSettings");

const PS4_URL = "http://127.0.0.1:9133/";
// The markup with its escaped apostrophes and quotes put back, to compare with the English words.
const plain = (markup: string): string => markup.replace(/&#x27;/g, "'").replace(/&quot;/g, '"');
const html = (p: Partial<Parameters<typeof MinionGuide>[0]> = {}): string =>
  plain(renderToStaticMarkup(<MinionGuide address={PS4_URL} on {...p} />));

describe("How to open Minion on your PS4 (Settings › This PS4 › Minion)", () => {
  it("walks through the app or the browser, the address, a bookmark, with no computer", () => {
    const h = html({ app: <div data-testid="the-app" /> });
    expect(h).toContain("How to open Minion on your PS4");
    // Four steps, in order: on (no computer), the app or the browser, typing the address, a bookmark.
    const steps = [...h.matchAll(/<li>(.*?)<\/li>/g)].map((m) => m[1]);
    expect(steps).toHaveLength(4);
    expect(steps[0]).toContain("No computer is needed");
    expect(steps[1]).toContain("PS4Upload Minion app");
    expect(steps[1]).toContain("Library › Internet Browser");
    // Seen on a PS4 Pro: the address bar is reached with the pointer and ✕; R2 is the keyboard's
    // Go key; △ opens the search box instead, so it is never named.
    expect(steps[2]).toContain("address bar");
    expect(steps[2]).toContain("✕");
    expect(steps[2]).toContain("R2");
    expect(steps[2]).toContain(PS4_URL);
    expect(h).not.toContain("△");
    expect(steps[3]).toContain("OPTIONS");
    expect(steps[3]).toContain("Add Bookmark");
    // The address, big and with a Copy button.
    expect(h).toContain(`data-testid="minion-url"`);
    expect(h).toContain(`>${PS4_URL}<`);
    expect(h).toMatch(/data-testid="minion-url"[^>]*class="[^"]*text-xl|class="[^"]*text-xl[^"]*"[^>]*data-testid="minion-url"/);
    expect(h).toContain(`data-testid="minion-url-copy"`);
    expect(h).toContain(">Copy<");
    // The app, and other devices only with the switch on.
    expect(h).toContain("PS4Upload Minion app");
    expect(h).toContain(`data-testid="the-app"`);
    expect(h).toContain(en.minion_settings_guide_other);
    expect(h).not.toContain("firewall");
  });

  it("shows no address while Minion is off or the address is not known", () => {
    for (const h of [html({ on: false }), html({ address: null })]) {
      expect(h).toContain("How to open Minion on your PS4");
      expect(h).not.toContain(`data-testid="minion-url"`);
      expect(h).toContain(en.minion_settings_url_wait);
    }
  });
});

const on: Extract<Ps4Minion, { supported: true }> = {
  supported: true,
  enabled: true,
  lan: false,
  lang: "",
  port: 9133,
  running: true,
  urls: { ps4: PS4_URL, lan: null },
};
const view = (p: Partial<Parameters<typeof Ps4MinionView>[0]> = {}): string =>
  plain(
    renderToStaticMarkup(
      <Ps4MinionView up state={on} busy={false} onApply={() => {}} onOpen={() => {}} app={<div data-testid="the-app" />} {...p} />,
    ),
  );

describe("Minion on this PS4", () => {
  it("asks to connect the helper while it is not running", () => {
    const h = view({ up: false });
    expect(h).toContain(en.minion_settings_ps4_connect);
    expect(h).not.toContain(`data-testid="minion-ps4-enabled"`);
  });

  it("asks to send the helper again when the helper is older", () => {
    const h = view({ state: { supported: false } });
    expect(h).toContain(en.minion_settings_ps4_update);
    expect(h).not.toContain(`data-testid="minion-ps4-enabled"`);
    expect(h).not.toContain(`data-testid="the-app"`);
  });

  it("on: the switch, the address the PS4 opens, the app, and other devices off", () => {
    const h = view();
    expect(h).toContain("PS4Upload Minion: On");
    expect(h).toMatch(/data-testid="minion-ps4-enabled"[^>]*checked|checked[^>]*data-testid="minion-ps4-enabled"/);
    expect(h).toContain(en.minion_settings_ps4_toggle_hint);
    expect(h).toContain(`>${PS4_URL}<`);
    expect(h).toContain(`data-testid="the-app"`);
    expect(h).toContain(en.minion_settings_lan_toggle);
    expect(h).toContain(en.minion_settings_lan_hint);
    expect(h).not.toMatch(/data-testid="minion-ps4-lan"[^>]*checked|checked[^>]*data-testid="minion-ps4-lan"/);
    expect(h).not.toContain(`data-testid="minion-lan-url"`);
    expect(h).not.toContain(`data-testid="minion-ps4-stopped"`);
  });

  it("says so when the pages do not answer", () => {
    expect(view({ state: { ...on, running: false } })).toContain(en.minion_settings_ps4_not_running);
  });

  it("off: no address, and other devices cannot be let in", () => {
    const h = view({ state: { ...on, enabled: false, running: false } });
    expect(h).toContain("PS4Upload Minion: Off");
    expect(h).not.toMatch(/data-testid="minion-ps4-enabled"[^>]*checked|checked[^>]*data-testid="minion-ps4-enabled"/);
    expect(h).not.toContain(`data-testid="minion-url"`);
    expect(h).toContain(en.minion_settings_url_wait);
    expect(h).toMatch(/data-testid="minion-ps4-lan"[^>]*disabled|disabled[^>]*data-testid="minion-ps4-lan"/);
    expect(h).not.toContain(`data-testid="minion-ps4-stopped"`);
  });

  it("other devices let in: their address with Copy and Open here", () => {
    const lan = "http://192.168.1.50:9133/";
    const h = view({ state: { ...on, lan: true, urls: { ps4: PS4_URL, lan } } });
    expect(h).toMatch(/data-testid="minion-ps4-lan"[^>]*checked|checked[^>]*data-testid="minion-ps4-lan"/);
    expect(h).toContain(`>${lan}<`);
    expect(h).toContain(`data-testid="minion-lan-url-copy"`);
    expect(h).toContain(`data-testid="minion-lan-url-open"`);
    expect(h).toContain(en.minion_settings_open_here);
  });
});

const pc: MinionSettings = {
  enabled: true,
  console: "192.168.1.50",
  lang: "",
  library: [],
  url: "http://192.168.1.10:19310/minion",
  appFile: null,
};
const pcView = (p: Partial<Parameters<typeof ComputerMinionView>[0]> = {}): string =>
  plain(
    renderToStaticMarkup(
      <ComputerMinionView addr="192.168.1.50" state={pc} busy={false} address={pc.url} onToggle={() => {}} {...p} />,
    ),
  );

describe("Minion from this computer", () => {
  it("is for what only the computer has, and shows its address while on for this PS4", () => {
    const h = pcView();
    expect(h).toContain(en.minion_settings_hint);
    expect(h).toContain("packages and game folders");
    expect(h).toMatch(/data-testid="minion-enabled"[^>]*checked|checked[^>]*data-testid="minion-enabled"/);
    expect(h).toContain(`>${pc.url}<`);
    expect(h).toContain("firewall");
  });

  it("is off by default, with no address", () => {
    const h = pcView({ state: { ...pc, enabled: false, url: null }, address: null });
    expect(h).not.toMatch(/data-testid="minion-enabled"[^>]*checked|checked[^>]*data-testid="minion-enabled"/);
    expect(h).not.toContain(`data-testid="minion-pc-url"`);
  });

  it("says whether Minion on the PS4 links to these pages", () => {
    expect(pcView({ state: { ...pc, appFile: { state: "written" } } })).toContain(en.minion_settings_app_file_ok);
    const failed = pcView({ state: { ...pc, appFile: { state: "failed", error: "unreachable" } } });
    expect(failed).toContain(en.minion_settings_app_file_failed);
    expect(failed).toContain('role="status"');
    for (const appFile of [null, { state: "pending" as const }, { state: "removed" as const }]) {
      expect(pcView({ state: { ...pc, appFile } })).not.toContain(`data-testid="minion-app-file"`);
    }
    // Off: nothing about it.
    expect(pcView({ state: { ...pc, enabled: false, appFile: { state: "failed" } } })).not.toContain(`data-testid="minion-app-file"`);
  });
});
