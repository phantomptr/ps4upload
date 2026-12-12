import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";

import type { TailnetCheck } from "../api/tailnet";
import { LinkDropBannerView } from "../layout/LinkDropBanner";
import { HelperSilenceNoticeView } from "./HelperSilenceNotice";
import { InviteView, inviteFor } from "./InviteSheet";
import { PathCheckView } from "./PathCheck";

const device: TailnetCheck["device"] = { backend: "none", enabled: false, signed_in: false, state: "off", system_detected: false };

describe("the connection's notices", () => {
  it("say which port answered on which way", () => {
    const c: TailnetCheck = {
      home: [
        { port: 9021, open: false, error: "no answer" },
        { port: 9130, open: false, error: "no answer" },
      ],
      tailnet: { backend: "builtin", ip: "100.64.0.9", online: true, checks: [{ port: 9130, open: true, error: null }] },
      tailnet_ip: "100.64.0.9",
      used: "builtin",
      device: { ...device, backend: "builtin", enabled: true, signed_in: true, state: "running" },
    };
    const html = renderToStaticMarkup(<PathCheckView c={c} />);
    expect(html).toContain("Payload loader (9021)");
    expect(html).toContain("PS4Upload helper (9130)");
    expect(html).toContain("100.64.0.9");
    expect(html).toContain("path-check-tailnet");
    // Nothing answered at home and no Tailscale address known here: says why it was not tried.
    const none = renderToStaticMarkup(
      <PathCheckView c={{ home: c.home, tailnet: null, tailnet_ip: null, tailnet_not_tried: "no_address", used: "none", device }} />,
    );
    expect(none).toContain("path-check-not-tried");
    expect(none).toContain("This device is not on Tailscale.");
  });

  it("give advice for a cable or Wi-Fi when the connection keeps dropping", () => {
    const hint = { kind: "keeps_dropping" as const, drops: 3, since_ms: 1, last_ms: 2 };
    const wired = renderToStaticMarkup(<LinkDropBannerView hint={hint} link={{ kind: "wired", at_ms: 1 }} onDismiss={() => {}} />);
    expect(wired).toContain("network cable and the router");
    const usb = renderToStaticMarkup(<LinkDropBannerView hint={{ ...hint, kind: "usb_wifi" }} link={null} onDismiss={() => {}} />);
    expect(usb).toContain("USB");
    expect(renderToStaticMarkup(<LinkDropBannerView hint={null} link={null} onDismiss={() => {}} />)).toBe("");
  });

  it("say what to do after the PS4 went silent, and that the app waits", () => {
    const view = { silence: { at_unix_ms: 1, helper_from: null, sent_by: "by_hand", seconds_after_send: 4 }, answeredSince: false, held: true };
    const html = renderToStaticMarkup(
      <MemoryRouter>
        <HelperSilenceNoticeView view={view} onDismiss={() => {}} />
      </MemoryRouter>,
    );
    expect(html).toContain("helper-silence-held");
    expect(html).toContain("/bug-report");
  });

  it("invite with a code and a link that carry only the addresses", () => {
    const invite = inviteFor("Living room", "192.168.1.50:9130", "100.64.0.9");
    expect(invite).toEqual({ name: "Living room", home: "192.168.1.50", tailnet: "100.64.0.9" });
    expect(inviteFor("x", "100.64.0.2", null)).toEqual({ name: "x", home: null, tailnet: "100.64.0.2" });
    const html = renderToStaticMarkup(
      <InviteView
        invite={invite}
        consoleName="Living room"
        state={{ rev: 1, now: 0, you: "me", requireApproval: true, asks: [{ id: "a", name: "Phone", ip: "192.168.1.9", at: 0 }], devices: [], events: [], ev: 0 }}
        busy={false}
        error={null}
        copied={false}
        onCopy={() => {}}
        onAskFirst={() => {}}
        onAnswer={() => {}}
      />,
    );
    expect(html).toContain("consoles-invite-qr");
    expect(html).toContain("ps4upload://console?n=Living+room&amp;h=192.168.1.50&amp;t=100.64.0.9");
    expect(html).toContain("consoles-invite-ask");
  });
});
