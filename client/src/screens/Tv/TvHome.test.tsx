import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { escapeGoesBack, escapeLeavesField, isTextField } from "../../layout/TvModeFrame";
import { isTvRoute, readTvPref, tvModeOn, tvModeWanted } from "../../state/tvMode";

// The screen reads the stores' live state, so what each test sets is what it shows.
vi.mock("zustand", async (orig) => {
  const { liveZustand } = await import("../../test-utils/liveZustand");
  return liveZustand(await orig<typeof import("zustand")>());
});

const { default: TvHome } = await import("./index");
const { useConsolesStore } = await import("../../state/consoles");
import { leaveAfterAsking, tvCardState, tvFocusTarget, tvPrimary } from "./tvCard";

const render = () =>
  renderToStaticMarkup(
    <MemoryRouter initialEntries={["/tv"]}>
      <TvHome />
    </MemoryRouter>,
  );

const has = (html: string, id: string) => html.includes(`data-testid="${id}"`);

describe("TV mode's home", () => {
  beforeEach(() => useConsolesStore.setState({ consoles: [], selected: null }));

  it("with no PS4: Add your PS4, joining a friend, and no Remote Play button", () => {
    const html = render();
    expect(html).toContain('data-state="none"');
    expect(html).toContain("No PS4 yet");
    expect(has(html, "tv-add")).toBe(true);
    expect(has(html, "tv-play")).toBe(false);
    expect(has(html, "tv-join-go")).toBe(true);
    expect(has(html, "tv-full-app")).toBe(true);
  });

  it("with a PS4: its name and a big Remote Play button first, as the main button", () => {
    useConsolesStore.setState({ consoles: [{ addr: "192.0.2.4", name: "Living room" }], selected: "192.0.2.4" });
    const html = render();
    expect(html).toContain("Living room");
    expect(has(html, "tv-play")).toBe(true);
    expect(html).toMatch(/data-testid="tv-play"[^>]*>|data-tv-primary=""[^>]*data-testid="tv-play"/);
    expect(html.indexOf('data-testid="tv-play"')).toBeLessThan(html.indexOf('data-testid="tv-join-go"'));
    // One PS4: nothing to switch to.
    expect(has(html, "tv-switch")).toBe(false);
  });

  it("with several PS4s: a switcher", () => {
    useConsolesStore.setState({
      consoles: [{ addr: "192.0.2.4" }, { addr: "192.0.2.5", name: "Bedroom" }],
      selected: "192.0.2.4",
    });
    expect(has(render(), "tv-switch")).toBe(true);
  });
});

describe("TV mode's card", () => {
  it("says what the PS4 is ready for", () => {
    const card = (over: Partial<Parameters<typeof tvCardState>[0]> = {}) =>
      tvCardState({ hasConsole: true, paired: true, streaming: false, power: "awake", ...over });
    expect(card({ hasConsole: false, streaming: true })).toBe("none");
    expect(card({ paired: null })).toBe("checking");
    expect(card({ paired: false, power: "rest" })).toBe("setup");
    expect(card()).toBe("on");
    expect(card({ power: "rest" })).toBe("rest");
    expect(card({ power: "unreachable" })).toBe("unreachable");
    expect(card({ power: "unknown" })).toBe("checking");
    expect(card({ streaming: true, paired: null })).toBe("playing");
  });

  it("its main button, and where the remote starts", () => {
    expect(tvPrimary("none")).toBe("add");
    expect(tvPrimary("setup")).toBe("setup");
    expect(tvPrimary("playing")).toBe("resume");
    for (const s of ["on", "rest", "unreachable", "checking"] as const) expect(tvPrimary(s)).toBe("play");
    expect(tvFocusTarget("play")).toBe("tv-play");
    // No PS4 of its own: joining a friend's game is what the screen is for.
    expect(tvFocusTarget("add")).toBe("tv-join-go");
  });

  it("Back leaves only on a yes", async () => {
    let left = 0;
    expect(await leaveAfterAsking(async () => false, () => left++)).toBe(false);
    expect(await leaveAfterAsking(async () => true, () => left++)).toBe(true);
    expect(left).toBe(1);
  });
});

describe("TV mode's switch", () => {
  it("on by itself on a TV unless turned off, and Full app rests it", () => {
    expect(readTvPref("on")).toBe(true);
    expect(readTvPref("off")).toBe(false);
    expect(readTvPref("")).toBeNull();
    expect(readTvPref(null)).toBeNull();
    expect(tvModeWanted(null, true)).toBe(true);
    expect(tvModeWanted(null, false)).toBe(false);
    expect(tvModeWanted(false, true)).toBe(false);
    expect(tvModeOn(true, false, false)).toBe(true);
    expect(tvModeOn(true, false, true)).toBe(false);
  });

  it("its own screens are the home and Remote Play", () => {
    expect(isTvRoute("/tv")).toBe(true);
    expect(isTvRoute("/play/")).toBe(true);
    expect(isTvRoute("/play/setup")).toBe(true);
    expect(isTvRoute("/install")).toBe(false);
  });
});

describe("Esc in TV mode", () => {
  const key = (over: Record<string, unknown> = {}) =>
    ({ key: "Escape", defaultPrevented: false, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, target: null, ...over }) as Parameters<
      typeof escapeGoesBack
    >[0];
  const field = { tagName: "INPUT", type: "text" } as unknown as EventTarget;

  it("goes back, unless a dialog takes it, a field is typed in, or the game has it", () => {
    expect(escapeGoesBack(key(), false)).toBe(true);
    expect(escapeGoesBack(key(), true)).toBe(false);
    expect(escapeGoesBack(key({ key: "Enter" }), false)).toBe(false);
    expect(escapeGoesBack(key({ defaultPrevented: true }), false)).toBe(false);
    expect(escapeGoesBack(key({ target: field }), false)).toBe(false);
    expect(escapeLeavesField(key({ target: field }), false)).toBe(true);
    const stage = { tagName: "DIV", closest: (s: string) => (s === "[data-own-arrows]" ? {} : null) } as unknown as EventTarget;
    expect(escapeGoesBack(key({ target: stage }), false)).toBe(false);
  });

  it("knows a field from a button", () => {
    expect(isTextField(field)).toBe(true);
    expect(isTextField({ tagName: "INPUT", type: "checkbox" } as unknown as EventTarget)).toBe(false);
    expect(isTextField({ tagName: "TEXTAREA" } as unknown as EventTarget)).toBe(true);
    expect(isTextField(null)).toBe(false);
  });
});
