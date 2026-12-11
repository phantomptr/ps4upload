import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";

import { installWindowStub } from "../../test-utils/storage";
import { PlayTogetherStartView, togetherStartKind, type PlayTogetherStartViewProps } from "./PlayTogetherStart";

const html = (el: ReactElement, at = "/") => renderToStaticMarkup(<MemoryRouter initialEntries={[at]}>{el}</MemoryRouter>);

const view = (p: Partial<PlayTogetherStartViewProps> = {}) =>
  html(
    <PlayTogetherStartView
      consoleName="Living room"
      canStart
      starting={false}
      startLabel="Start and invite"
      onStart={() => {}}
      playAs={null}
      invites="anywhere"
      {...p}
    />,
  );

afterEach(() => vi.unstubAllGlobals());

describe("Start and invite", () => {
  it("says what it is, the console, and one button: no network to choose", () => {
    installWindowStub();
    const out = view();
    // The Play Room's words, and its create form (name, size, who can see it, password).
    expect(out).toContain("Play your PS4 games with friends");
    expect(out).toContain('data-testid="room-create"');
    expect(out).toContain('data-testid="room-vis-public"');
    expect(out).toContain('data-testid="room-password"');
    expect(out).toMatch(/data-testid="pt-start-console">.*Living room/);
    // The room comes first; Open room is the last stage's.
    expect(out).toContain('data-testid="room-setup-next"');
    expect(out).not.toContain("pt-start-invite");
    const last = view({ startAt: "check" });
    expect(last).toMatch(/<button[^>]*data-testid="pt-start-invite"[^>]*>[\s\S]*Start and invite<\/button>/);
    expect(last).not.toMatch(/<button[^>]* disabled=""[^>]*data-testid="pt-start-invite"/);
    // One link that works anywhere: its hint and the support line, no Local or Internet choice.
    expect(out).toContain('data-testid="pt-start-net-internet-hint"');
    expect(out).toContain('data-testid="pt-start-net-internet-support"');
    expect(out).not.toContain("pt-start-net-home");
    expect(out).not.toContain('data-testid="pt-start-net-internet"');
  });

  it("a console not set up: the button is greyed out", () => {
    installWindowStub();
    expect(view({ canStart: false, consoleName: null, startAt: "check" })).toMatch(/<button[^>]* disabled=""[^>]*data-testid="pt-start-invite"/);
  });

  it("an old saved Internet choice changes nothing", () => {
    installWindowStub({ "ps4upload.pt_network": "internet" });
    expect(view()).not.toContain("pt-start-net-home");
  });

  it("only on the Wi-Fi in the settings: said, with the way there", () => {
    installWindowStub();
    const off = view({ invites: "wifi" });
    expect(off).toContain('data-testid="pt-start-net-off"');
    expect(off).toContain("Invites work only on your Wi-Fi");
    expect(off).toContain("Open settings");
    expect(off).not.toContain("pt-start-net-internet-hint");
  });

  it("an engine with no internet invites, or not read yet: nothing about networks", () => {
    installWindowStub();
    for (const invites of [null, undefined]) {
      const out = view({ invites });
      expect(out).not.toContain("pt-start-net");
    }
  });

  it("starts, switches from another console, or shows the stream started elsewhere", () => {
    const base = { otherStream: false, streaming: false, elsewhere: null, host: "10.0.0.2" };
    expect(togetherStartKind(base)).toBe("start");
    expect(togetherStartKind({ ...base, otherStream: true, streaming: true })).toBe("switch");
    // Started from the API or MCP (the engine has it, this app does not show it).
    expect(togetherStartKind({ ...base, elsewhere: "10.0.0.2" })).toBe("attach");
    // Elsewhere on another console: this one starts as usual.
    expect(togetherStartKind({ ...base, elsewhere: "10.0.0.9" })).toBe("start");
  });
});
