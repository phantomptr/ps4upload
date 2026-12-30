import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, it } from "vitest";

import { readSavedRoom } from "../../../lib/room/room";
import { installWindowStub } from "../../../test-utils/storage";
import { readJoinState, readProfiles } from "../playTogetherState";
import { PlayTogetherStartView, type PlayTogetherStartViewProps } from "../PlayTogetherStart";
import { FrontUserNeed } from "./RoomReadyChecklist";
import { setupSummary } from "./RoomSetupFlow";
import { assignOptions, consoleUsers, draftFacts, preselect, readyChecks } from "./roomSetup";

const tr = ((key: string, vars: Record<string, string | number> | undefined, fallback: string) => {
  void key;
  return fallback.replace(/\{(\w+)\}/g, (m, k: string) => (vars && k in vars ? String(vars[k]) : m));
}) as Parameters<typeof setupSummary>[0];

describe("the room in one line", () => {
  it("size, who can see it, a password", () => {
    expect(setupSummary(tr, { size: 3, visibility: "public", password: true })).toBe("3 players · Public · password on");
    expect(setupSummary(tr, { size: 2, visibility: "private", password: false })).toBe("2 players · Private");
  });

  it("what the form opens", () => {
    expect(draftFacts({ size: 4, visibility: "public", password: "abcd" }, null, 3)).toEqual({ size: 4, visibility: "public", password: true, passwordLetsIn: false, watch: false });
    expect(draftFacts({ size: 4 }, null, 3, 2)).toEqual({ size: 2, visibility: "private", password: false, passwordLetsIn: false, watch: false });
    // "Just watch" stays for the next room, until the host picks the other.
    const last = readSavedRoom({ watch_only: true });
    expect(draftFacts({}, last, 2).watch).toBe(true);
    expect(draftFacts({ watch_only: false }, last, 2).watch).toBe(false);
  });
});

describe("the PS4's users, where the engine names them", () => {
  const join = readProfiles({
    users: [
      { id: 1, name: "Me", foreground: false },
      { id: 2, name: "Kid", foreground: true },
      { id: 3, name: "Guest" },
    ],
    host_user: { id: 1, name: "Me" },
  });

  it("the host is the one chosen, else the one Remote Play plays as, else the one in front", () => {
    expect(consoleUsers(join).find((u) => u.host)?.name).toBe("Me");
    const unchosen = { ...join, hostUser: null };
    expect(consoleUsers(unchosen, 3).find((u) => u.host)?.name).toBe("Guest");
    expect(consoleUsers(unchosen).find((u) => u.host)?.name).toBe("Kid");
    // Not on the PS4 now: the one in front.
    expect(consoleUsers(unchosen, 99).find((u) => u.host)?.name).toBe("Kid");
  });

  it("someone else in front is said, with how to switch back", () => {
    const { front } = readyChecks(true, consoleUsers(join));
    expect(front).toEqual({ kind: "switch", name: "Me", other: "Kid" });
    const out = renderToStaticMarkup(<FrontUserNeed front={front as never} />);
    expect(out).toContain("Kid is in front on the PS4. Switch back to Me:");
  });

  it("a player's list never has the host's, and starts from last time's", () => {
    const [ann, ben] = readJoinState({
      open: true,
      guests: [
        { id: 7, name: "Ann", player: 2, state: "playing", last_user: { id: 2, name: "Kid" } },
        { id: 8, name: "Ben", player: 3, state: "playing", plays_as: { id: 3, name: "Guest" } },
      ],
    }).guests;
    const list = assignOptions(consoleUsers(join), [ann, ben], ann);
    expect(list.map((o) => [o.name, o.why?.kind ?? null])).toEqual([
      ["Kid", null],
      ["Guest", "playing"],
    ]);
    expect(preselect(list, ann)).toBe(2);
  });
});

describe("Share your screen with a friend: one screen", () => {
  beforeEach(() => installWindowStub());
  const view = (p: Partial<PlayTogetherStartViewProps> = {}) =>
    renderToStaticMarkup(
      <MemoryRouter>
        <PlayTogetherStartView consoleName="Living room" host="10.0.0.2" canStart starting={false} onStart={() => {}} playAs={null} invites="anywhere" most={2} {...p} />
      </MemoryRouter>,
    );
  /** The filled buttons on show: one main thing to press. */
  const main = (out: string) => [...out.matchAll(/data-testid="(pt-start-invite|room-setup-play|room-setup-next)"/g)].map((m) => m[1]);

  it("one press starts it: no steps, the room in one line, its choices folded", () => {
    const out = view();
    expect(main(out)).toEqual(["pt-start-invite"]);
    expect(out).toContain("Start and get the link");
    expect(out).toContain("2 players · Private");
    expect(out).toContain("Only people with your link, and people you&#x27;ve played with, can ask to join. Someone new gets in only when you press Let in.");
    expect(out).not.toContain('data-testid="room-create"');
    expect(out).toContain('data-testid="room-setup-change"');
    expect(view({ startOpen: true })).toContain('data-testid="room-create"');
  });

  it("says the friend needs only a browser, and nothing is installed; not tested much, once", () => {
    const out = view();
    expect(out).toContain("You send a link, they open it in any browser. Nothing to install.");
    expect(out.match(/little testing on real PS4s/g)).toHaveLength(1);
  });

  it("Play not set up: the button is the way there, not a greyed out Open", () => {
    const out = view({ canStart: false, setup: { done: 3, total: 7 } });
    expect(main(out)).toEqual(["room-setup-play"]);
    expect(out).toContain("3 of 7 steps are done.");
    expect(out).not.toMatch(/<button[^>]* disabled=""/);
  });

  it("a stream already runs: only the link is left to get", () => {
    const out = view({ streamingHere: true });
    expect(main(out)).toEqual(["pt-start-invite"]);
    expect(out).toContain("Get the link");
    expect(out).not.toContain("Starts Remote Play");
  });

  it("the last room was Public: said before it opens", () => {
    expect(view({ saved: readSavedRoom({ visibility: "public" }) })).toContain("Anyone can find this room and ask to join.");
  });

  it("a password that lets people in without asking is not called a room only you let in", () => {
    const out = view({ saved: readSavedRoom({ password: true, approval: { friends: true, password: true } }) });
    expect(out).toContain("The password lets people in without asking");
    expect(out).not.toContain("only when you press Let in");
  });

  it("the size only where this PS4 takes more than one friend", () => {
    expect(view({ most: 4, startOpen: true })).toContain('data-testid="room-size-4"');
    const one = view({ most: 2, startOpen: true });
    expect(one).not.toContain('data-testid="room-size"');
    expect(one).toContain("One friend plays at a time");
  });
});
