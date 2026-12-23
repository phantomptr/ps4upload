import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { noteConsoleLights, resetRpRefusals } from "../../lib/rpRefusals";
import { RefusalHints } from "./RefusalHints";

// Server rendering reads a store's first state, so plain stand-ins that can change.
const h = vi.hoisted(() => ({
  consoles: [] as { addr: string; name: string }[],
  byAddr: {} as Record<string, unknown>,
}));
vi.mock("../../state/consoles", () => ({
  useConsolesStore: Object.assign((sel: (s: unknown) => unknown) => sel({ consoles: h.consoles }), { getState: () => ({ select: () => {} }) }),
}));
vi.mock("../../state/consoleStatus", () => ({
  useConsoleStatusStore: (sel: (s: unknown) => unknown) => sel({ byAddr: h.byAddr }),
}));
vi.mock("../../components/ConsoleNextStep", () => ({ ConsoleNextStep: () => null }));
vi.mock("../../components/SendHelperHere", () => ({ SendHelperHere: () => <button data-testid="send-helper" /> }));

const A = { addr: "192.168.1.5", name: "Living room" };
const B = { addr: "192.168.1.6", name: "Bedroom" };
const hints = () => renderToStaticMarkup(<RefusalHints addr={A.addr} name={A.name} onRetry={() => {}} />);

afterEach(() => {
  resetRpRefusals();
  h.consoles = [];
  h.byAddr = {};
});

describe("a refused start on the Play screen", () => {
  it("says the helper is not running first, with Send helper and then Try again", () => {
    h.consoles = [A];
    h.byAddr = { [A.addr]: { light: "idle" } };
    const html = hints();
    expect(html).toContain("helper is not running on Living room");
    const send = html.indexOf('data-testid="send-helper"');
    const retry = html.indexOf('data-testid="rp-refusal-retry"');
    expect(send).toBeGreaterThan(0);
    expect(retry).toBeGreaterThan(send);
  });

  it("says a console just back may still be starting up, and to restart it fully if it keeps refusing", () => {
    h.consoles = [A];
    noteConsoleLights({ [A.addr]: { light: "down" } }, Date.now() - 30_000);
    h.byAddr = { [A.addr]: { light: "up" } };
    const html = hints();
    expect(html).toContain('data-testid="rp-refusal-just-back"');
    expect(html).toContain("restart it fully (not rest mode)");
    expect(html).not.toContain('data-testid="rp-refusal-helper"');
  });

  it("names the console Play is set to and offers the one that answers", () => {
    h.consoles = [A, B];
    h.byAddr = { [A.addr]: { light: "down" }, [B.addr]: { light: "up" } };
    const html = hints();
    expect(html).toContain("Play is set to Living room, but Bedroom is the console that answers now.");
    expect(html).toContain("Switch to Bedroom");
  });

  it("adds nothing when none of that is so", () => {
    h.consoles = [A];
    h.byAddr = { [A.addr]: { light: "up" } };
    expect(hints()).toBe("");
  });
});
