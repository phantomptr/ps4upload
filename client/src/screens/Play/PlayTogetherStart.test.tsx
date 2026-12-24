import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";

import { installWindowStub } from "../../test-utils/storage";
import { PlayTogetherStartView, readFor, type PlayTogetherStartViewProps } from "./PlayTogetherStart";

const html = (el: ReactElement, at = "/") => renderToStaticMarkup(<MemoryRouter initialEntries={[at]}>{el}</MemoryRouter>);

/** The room's choices are open: where invites work is said there. */
const view = (p: Partial<PlayTogetherStartViewProps> = {}) =>
  html(<PlayTogetherStartView consoleName="Living room" canStart starting={false} onStart={() => {}} playAs={null} invites="anywhere" startOpen {...p} />);

afterEach(() => vi.unstubAllGlobals());

describe("Share your screen with a friend", () => {
  it("says what it is, the console, and one button: no network to choose", () => {
    installWindowStub();
    const out = view();
    expect(out).toContain("Share your screen with a friend");
    expect(out).toContain('data-testid="room-create"');
    expect(out).toContain('data-testid="room-vis-public"');
    expect(out).toContain('data-testid="room-password"');
    expect(out).toMatch(/data-testid="pt-start-console">.*Living room/);
    expect(out).toMatch(/<button[^>]*data-testid="pt-start-invite"[^>]*>[\s\S]*Start and get the link<\/button>/);
    // One link that works anywhere: its hint and the support line, no Local or Internet choice.
    expect(out).toContain('data-testid="pt-start-net-internet-hint"');
    expect(out).toContain('data-testid="pt-start-net-internet-support"');
    expect(out).not.toContain("pt-start-net-home");
    expect(out).not.toContain('data-testid="pt-start-net-internet"');
  });

  it("not known yet whether it can start: the button waits", () => {
    installWindowStub();
    expect(view({ canStart: false, consoleName: null })).toMatch(/<button[^>]* disabled=""[^>]*data-testid="pt-start-invite"/);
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

  it("another PS4's room settings never start this one's form", () => {
    const got = { host: "10.0.0.2", invites: "wifi" as const, savedSize: 3, saved: null };
    expect(readFor(got, "10.0.0.2").savedSize).toBe(3);
    expect(readFor(got, "10.0.0.9")).toEqual({ invites: undefined, savedSize: 4, saved: null });
  });
});
