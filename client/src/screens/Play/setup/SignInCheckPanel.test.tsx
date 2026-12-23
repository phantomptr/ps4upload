import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("../../../components/SendHelperHere", () => ({ SendHelperHere: () => <button data-testid="send-helper" /> }));

import { signInCheck, type SignInCheckInput } from "../../../lib/signInCheck";
import type { SignInMark } from "../../../lib/signInMark";
import { SignInCheckPanel } from "./SignInCheckPanel";

const files = (there: boolean) => ({ authDat: there, configDat: there, accountDat: there, tokenDat: there });
const UID = 0x10000000;
const MARK: SignInMark = { uid: UID, slot: 1, name: "Alice", bootSec: 1000, from: "project" };
const READ = { signedIn: true, userId: UID, name: "Alice", hasAccount: true, paired: null, users: [] };

function panel(over: Partial<SignInCheckInput>, now = "Alice"): string {
  const i: SignInCheckInput = {
    mark: MARK,
    connected: true,
    phase: { kind: "back", mark: MARK },
    read: READ,
    np: { signedIn: false, activated: true, files: files(false) },
    ...over,
  };
  return renderToStaticMarkup(
    <SignInCheckPanel addr="192.0.2.10" check={signInCheck(i)} mark={i.mark} now={now} onOpen={() => {}} />,
  );
}

const likely = (html: string) => html.match(/data-cause="([a-z_]+)"/)?.[1];

describe("Play › Set up after the restart", () => {
  it("helper not back: says to run the jailbreak and send the helper, with the button", () => {
    const html = panel({ connected: false, phase: { kind: "none" }, np: null });
    expect(likely(html)).toBe("helper_away");
    expect(html).toContain("run your jailbreak on the PS4, then send the helper again");
    expect(html).toContain('data-testid="send-helper"');
  });

  it("not restarted yet: says to restart", () => {
    const html = panel({ phase: { kind: "restart", mark: MARK } });
    expect(likely(html)).toBe("not_restarted");
    expect(html).toContain("only uses it after a restart");
  });

  it("another user signed in: names both", () => {
    const html = panel({ read: { ...READ, userId: 0x10000001, name: "Bob" } }, "Bob");
    expect(likely(html)).toBe("other_user");
    expect(html).toContain("Bob is signed in on the PS4, but the sign-in was run for Alice");
  });

  it("account ID gone: points to step 3", () => {
    const html = panel({ read: { ...READ, hasAccount: false } });
    expect(likely(html)).toBe("not_activated");
    expect(html).toContain("Open step 3");
    expect(html).toContain("Open the account ID step");
  });

  it("a picked file: suggests the project's build, then the general advice", () => {
    const html = panel({ mark: { ...MARK, from: "file" } });
    expect(likely(html)).toBe("file_version");
    expect(html).toContain('data-testid="play-setup-signin-more"');
    expect(html).toContain('data-testid="play-setup-open-signin"');
  });

  it("nothing found wrong, still not signed in: the PS4 did not keep it", () => {
    const html = panel({});
    expect(likely(html)).toBe("not_kept");
    expect(html).toContain("it no longer holds the sign-in for Alice");
  });

  it("gone once the PS4 shows the account signed in", () => {
    expect(panel({ np: { signedIn: true, activated: true, files: files(true) } })).toBe("");
  });
});
