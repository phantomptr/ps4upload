import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, it } from "vitest";

import { installWindowStub } from "../../../test-utils/storage";
import { PlayTogetherStartView, type PlayTogetherStartViewProps } from "../PlayTogetherStart";
import { RoomReadyChecklist, type Readiness } from "./RoomReadyChecklist";
import { noteText, setupSummary } from "./RoomSetupFlow";
import { canGoTo, draftFacts, readyChecks, setupNotes, setupStages } from "./roomSetup";

const tr = ((key: string, vars: Record<string, string | number> | undefined, fallback: string) => {
  void key;
  return fallback.replace(/\{(\w+)\}/g, (m, k: string) => (vars && k in vars ? String(vars[k]) : m));
}) as Parameters<typeof setupSummary>[0];

describe("the check: Remote Play set up", () => {
  it("not set up: one thing left, said before opening; set up, or not read yet: nothing", () => {
    expect(readyChecks(true).left).toBe(0);
    expect(readyChecks(false).left).toBe(1);
    expect(setupNotes({ checks: readyChecks(true) })).toEqual([]);
    expect(setupNotes({})).toEqual([]);
    expect(setupNotes({ checks: readyChecks(false) }).map((n) => noteText(tr, n))).toEqual(["Remote Play isn't set up for this PS4 yet."]);
  });

  it("the summary line", () => {
    expect(setupSummary(tr, { size: 3, visibility: "public", password: true })).toBe("3 players · Public · password on");
    expect(setupSummary(tr, { size: 2, visibility: "private", password: false })).toBe("2 players · Private");
  });

  const list = (ready: Readiness, most = 2) =>
    renderToStaticMarkup(
      <MemoryRouter>
        <RoomReadyChecklist ready={ready} most={most} />
      </MemoryRouter>,
    );

  it("says what to do next, and how friends play on this PS4", () => {
    const ok = list({ read: true, unread: false, paired: true });
    expect(ok).toContain("Remote Play is set up.");
    expect(ok).toContain("Ready");
    expect(ok).toContain("One friend plays at a time");
    const todo = list({ read: true, unread: false, paired: false }, 4);
    expect(todo).toContain("1 thing left");
    expect(todo).toContain('data-testid="room-setup-check-rp-go"');
    expect(todo).toContain("Players need a game with local multiplayer");
    expect(list({ read: false, unread: false, paired: false })).not.toContain("room-setup-need");
  });
});

describe("Create a Play Room in stages", () => {
  beforeEach(() => installWindowStub());
  const view = (p: Partial<PlayTogetherStartViewProps> = {}) =>
    renderToStaticMarkup(
      <MemoryRouter>
        <PlayTogetherStartView
          consoleName="Living room"
          host="10.0.0.2"
          canStart
          starting={false}
          startLabel="Open room"
          onStart={() => {}}
          playAs={null}
          invites="anywhere"
          {...p}
        />
      </MemoryRouter>,
    );

  it("starts at The room, with the steps listed; later steps can't be clicked", () => {
    const out = view();
    expect(out).toContain('data-stage="room"');
    for (const s of ["room", "ready", "check"]) expect(out).toContain(`data-testid="room-setup-step-${s}"`);
    expect(out).toMatch(/<button type="button" disabled="" [^>]*data-testid="room-setup-step-check"/);
    expect(out).toContain('data-testid="room-create"');
    expect(out).toContain('data-testid="room-setup-next"');
  });

  it("the size only where this PS4 takes more than one friend", () => {
    expect(view({ most: 4 })).toContain('data-testid="room-size-4"');
    const one = view({ most: 2 });
    expect(one).not.toContain('data-testid="room-size"');
    expect(one).toContain("One friend plays at a time");
  });

  it("forward only with Next; back to any earlier step", () => {
    const st = setupStages();
    expect(st).toEqual(["room", "ready", "check"]);
    expect(canGoTo(st, "ready", "check")).toBe(false);
    expect(canGoTo(st, "ready", "room")).toBe(true);
    expect(canGoTo(st, "check", "ready")).toBe(true);
  });

  it("what the form opens", () => {
    expect(draftFacts({ size: 4, visibility: "public", password: "abcd" }, null, 3)).toEqual({ size: 4, visibility: "public", password: true });
    expect(draftFacts({ size: 4 }, null, 3, 2)).toEqual({ size: 2, visibility: "private", password: false });
  });
});
