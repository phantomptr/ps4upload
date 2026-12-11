import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";

import type { RpSignedIn } from "../../api/remotePlay";
import { AddUserGuide } from "./setup/AddUserGuide";
import { SameUserHeadsUp, StreamsAs } from "./StreamUserNotes";

// No DOM here (vitest runs in node): static markup, asserting on what is shown.
const html = (node: React.ReactNode) => renderToStaticMarkup(<MemoryRouter>{node}</MemoryRouter>);

describe("Streams as", () => {
  it("names the user, with the way to another one", () => {
    const out = html(<StreamsAs name="Alice" />);
    expect(out).toContain("Streams as");
    expect(out).toContain('data-testid="rp-streams-as-name"');
    expect(out).toContain("Alice");
    expect(out).toContain("Stream as another user…");
  });

  it("leaves the name out when the pairing has none, and keeps the way to another user", () => {
    const out = html(<StreamsAs name={null} />);
    expect(out).not.toContain("Streams as");
    expect(out).toContain('data-testid="rp-streams-as-other"');
  });
});

describe("the heads-up before the couch", () => {
  it("names the user when known, and only offers a way out (no blocking)", () => {
    const out = html(<SameUserHeadsUp name="Alice" />);
    expect(out).toContain("You&#x27;re signed in on the PS4 as Alice, the same user this stream uses.");
    expect(out).toContain('data-testid="rp-same-user-other"');
    expect(html(<SameUserHeadsUp name={null} />)).toContain("The user in use on the PS4 is the same user this stream uses.");
  });
});

describe("Add another PS4 user", () => {
  const alice = [{ id: "aaaaaaaa", name: "Alice", chosen: true, accountKnown: true }];
  const guide = (read: RpSignedIn | null, connected = true) =>
    html(
      <AddUserGuide
        users={alice}
        read={read}
        connected={connected}
        autoPair
        userReady
        pairing={false}
        pairError={null}
        onPair={() => {}}
        onPin={() => {}}
        onClose={() => {}}
      />,
    );
  const front = (paired: string | null): RpSignedIn => ({ signedIn: true, userId: 1, name: "Someone", hasAccount: true, paired, users: [] });

  it("starts by asking to switch while the paired user is in front", () => {
    const out = guide(front("aaaaaaaa"));
    expect(out).toContain('data-state="paired_in_front"');
    expect(out).toContain("Alice is in use on the PS4, and is already paired. Switch to the other user.");
    expect(out).toContain('data-testid="rp-add-user-step-switch" data-done="no"');
  });

  it("ticks the first step when another user is in front", () => {
    const out = guide(front(null));
    expect(out).toContain('data-state="new_in_front"');
    expect(out).toContain('data-testid="rp-add-user-step-switch" data-done="yes"');
  });

  it("works without the helper: says it can't see, and pairing waits for a connection", () => {
    const out = guide(null, false);
    expect(out).toContain('data-state="unknown"');
    expect(out).toContain("This app can&#x27;t see which user is in use on the PS4.");
    expect(out).toMatch(/data-testid="rp-add-user-pair"[^>]*disabled|disabled[^>]*data-testid="rp-add-user-pair"/);
  });
});
