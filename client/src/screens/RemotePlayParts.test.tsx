import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("../state/lang", async (orig) => ({
  ...(await orig<typeof import("../state/lang")>()),
  useTr: () => (key: string, vars?: Record<string, string | number>) => (vars ? `${key} ${JSON.stringify(vars)}` : key),
}));

const { ControllerSetup, KeyboardBox, PasscodeBox, StatusFailed, heldNames } = await import("./RemotePlayParts");
const { PadButton } = await import("../lib/rpPad");
const { DEFAULT_CONTROLLER_PREFS } = await import("../lib/rpControllerPrefs");

describe("a state that could not be read", () => {
  it("says why and offers Retry, which waits while a retry runs", () => {
    const html = renderToStaticMarkup(<StatusFailed error="no answer" retrying={false} onRetry={() => {}} />);
    expect(html).toContain('role="alert"');
    expect(html).toContain("no answer");
    const button = (h: string) => h.slice(h.indexOf("<button"), h.indexOf(">", h.indexOf("<button")) + 1);
    expect(html.slice(html.indexOf("<button"))).toContain("retry");
    expect(button(html)).not.toContain(` disabled=""`);
    const busy = renderToStaticMarkup(<StatusFailed error="no answer" retrying onRetry={() => {}} />);
    expect(button(busy)).toContain(` disabled=""`);
  });
});

describe("the passcode box", () => {
  it("asks for four digits, and says when the last ones were wrong", () => {
    const first = renderToStaticMarkup(<PasscodeBox retry={false} onSend={() => {}} onCancel={() => {}} />);
    expect(first).toContain("rp_passcode_title");
    expect(first).toContain('maxLength="4"');
    expect(first).toContain('type="password"');
    expect(first).not.toContain("rp_passcode_retry");
    // Nothing typed yet: Send waits.
    expect(first).toMatch(/<button[^>]*type="submit"[^>]*disabled/);
    const again = renderToStaticMarkup(<PasscodeBox retry onSend={() => {}} onCancel={() => {}} />);
    expect(again).toContain("rp_passcode_retry");
  });
});

describe("the keyboard box", () => {
  it("starts with the text the PS4's field holds", () => {
    const html = renderToStaticMarkup(<KeyboardBox text="hello" onText={() => {}} onDone={() => {}} />);
    expect(html).toContain('value="hello"');
    expect(html).toContain("rp_keyboard_done");
  });
});

describe("the controller setup", () => {
  it("shows the dead zone and a row per button", () => {
    const html = renderToStaticMarkup(<ControllerSetup prefs={{ ...DEFAULT_CONTROLLER_PREFS, deadzone: 0.12 }} onChange={() => {}} />);
    expect(html).toContain("rp_ctrl_deadzone {&quot;percent&quot;:12}");
    expect(html).toContain("rp_ctrl_none");
    expect((html.match(/<select/g) ?? []).length).toBe(18);
  });

  it("names the buttons held", () => {
    const name = (id: string) => id;
    expect(heldNames(PadButton.CROSS | PadButton.PS, 0, 255, name)).toEqual(["cross", "r2", "ps"]);
    expect(heldNames(0, 100, 0, name)).toEqual([]);
  });
});
