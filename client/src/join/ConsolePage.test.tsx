import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("../state/lang", () => ({
  useTr:
    () =>
    (key: string, vars?: Record<string, string | number>, fallback?: string) => {
      let s = fallback ?? key;
      for (const [k, v] of Object.entries(vars ?? {})) s = s.replace(`{${k}}`, String(v));
      return s;
    },
}));
const saved = vi.hoisted(() => ({ invite: null as { link: string; name: string | null } | null }));
vi.mock("./consoleHandoff", async (orig) => ({
  ...(await orig<typeof import("./consoleHandoff")>()),
  freshInvite: () => saved.invite,
}));

import { ConsolePage, ConsoleStep, resultText } from "./ConsolePage";

const TARGET = { room: "A".repeat(21) + "h", t: "n0nce-AB_9", hub: "ps4hub.phantomptr.com" };
const LOBBY = `https://ps4upload.phantomptr.com/join/#lobby=${"L".repeat(22)}&hub=ps4hub.phantomptr.com&via=rooms&n=Alex&tag=1A2B`;

function page(link: string | null): string {
  saved.invite = link ? { link, name: "Alex" } : null;
  return renderToStaticMarkup(<ConsolePage target={TARGET} />);
}

describe('"Watch on my console" beside "Play on my PS4 / PS5"', () => {
  it("is offered for a room whose card said it takes viewers", () => {
    for (const w of ["1", "2"]) {
      const html = page(`${LOBBY}&watch=${w}`);
      expect(html).toContain('data-testid="handoff-send"');
      expect(html).toContain('data-testid="handoff-watch"');
      expect(html).toContain("Watch Alex&#x27;s game on your console");
    }
  });

  it("is not offered where watching isn't known to be allowed", () => {
    for (const link of [LOBBY, `${LOBBY}&watch=0`, `http://192.168.1.10:18800/join#i=${"0f".repeat(16)}&n=Alex`]) {
      const html = page(link);
      expect(html, link).toContain('data-testid="handoff-send"');
      expect(html, link).not.toContain('data-testid="handoff-watch"');
    }
    // no invite on this phone: neither (the paste form)
    expect(page(null)).not.toContain('data-testid="handoff-watch"');
  });
});

describe("the TV's QR code with no invite on this phone", () => {
  it("says to open the friend's room first, with a room code box under it", () => {
    const html = page(null);
    expect(html).toContain("Scan your friend&#x27;s room QR code or open their room link first. Then choose Play on my PS4 / PS5.");
    expect(html.indexOf('data-testid="handoff-need-invite"')).toBeLessThan(html.indexOf('data-testid="handoff-code"'));
    expect(html).toContain('data-testid="handoff-code-password"');
    expect(html).not.toContain("5 minutes");
    expect(html).not.toContain('data-testid="handoff-link"');
  });

  it("with no QR code either: only the message", () => {
    saved.invite = null;
    const html = renderToStaticMarkup(<ConsolePage target={null} />);
    expect(html).toContain('data-testid="handoff-need-invite"');
    expect(html).not.toContain('data-testid="handoff-code"');
  });
});

describe("the console's code step", () => {
  it("a page on the home network handed its link over: the code box, the QR line", () => {
    saved.invite = { link: `http://192.168.1.10:18800/join#i=${"0f".repeat(16)}&n=Alex`, name: "Alex" };
    const html = renderToStaticMarkup(<ConsolePage target={null} />);
    expect(html).toContain('data-testid="console-step"');
    expect(html).toContain("Open PS4Upload Play on your console and type the code on its screen.");
    expect(html).toContain('data-testid="console-code"');
    expect(html).toContain("Or scan the QR code on your TV with this phone&#x27;s camera.");
    // an invite has no password
    expect(html).not.toContain('data-testid="console-password"');
  });

  it("asks a room's password on the phone", () => {
    const html = renderToStaticMarkup(<ConsoleStep invite={{ link: `${LOBBY}&pw=1`, name: "Alex" }} onBack={() => {}} />);
    expect(html).toContain('data-testid="console-password"');
    expect(html).toContain('data-testid="console-back"');
  });

  it("the QR code's page asks the password only where it goes sealed", () => {
    saved.invite = { link: `${LOBBY}&pw=1`, name: "Alex" };
    expect(renderToStaticMarkup(<ConsolePage target={TARGET} />)).not.toContain('data-testid="handoff-room-password"');
    expect(renderToStaticMarkup(<ConsolePage target={{ ...TARGET, k: "B".repeat(87) }} />)).toContain('data-testid="handoff-room-password"');
  });

  it("says each answer with its next step", () => {
    const tr = ((_k: string, _v: unknown, f?: string) => f ?? _k) as Parameters<typeof resultText>[0];
    expect(resultText(tr, "update")).toBe("Update PS4Upload Play on your console.");
    expect(resultText(tr, "ok")).toBe("Sent. Look at your TV.");
    expect(resultText(tr, "refused")).toBe("Your console couldn't take that invite.");
    expect(resultText(tr, "stale")).toBe("That code isn't valid anymore. Look at your TV for the current one.");
    expect(resultText(tr, "not_open")).toBe("Open PS4Upload Play on your console first.");
    expect(resultText(tr, "busy")).toBe("Too many tries. Wait a minute, then try again.");
  });
});
