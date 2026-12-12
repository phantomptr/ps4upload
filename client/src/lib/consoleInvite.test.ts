import { describe, expect, it } from "vitest";
import { inviteAddr, inviteLink, isTailnetIp, parseInvite } from "./consoleInvite";

describe("invite links", () => {
  it("carry a PS4's name and addresses and read back the same", () => {
    const inv = { name: "Living room", home: "192.168.1.50", tailnet: "100.64.0.9" };
    const link = inviteLink(inv);
    expect(link.startsWith("ps4upload://console?")).toBe(true);
    expect(parseInvite(`  ${link}\n`)).toEqual(inv);
    expect(inviteAddr(inv)).toBe("192.168.1.50");
    expect(inviteAddr({ ...inv, home: null })).toBe("100.64.0.9");
  });

  it("take nothing that is not an invite with an address", () => {
    expect(parseInvite("ps4upload://console?n=x")).toBeNull();
    expect(parseInvite("ps4upload://games")).toBeNull();
    expect(parseInvite("https://example.com/console?h=192.168.1.50")).toBeNull();
    expect(parseInvite("192.168.1.50")).toBeNull();
    expect(parseInvite("ps4upload://console?h=bad%20host%3Cscript%3E")).toBeNull();
    expect(parseInvite(`ps4upload://console?h=192.168.1.50&n=${"a".repeat(80)}`)?.name).toHaveLength(40);
  });

  it("know Tailscale's addresses", () => {
    expect(isTailnetIp("100.64.0.1")).toBe(true);
    expect(isTailnetIp("100.127.255.1")).toBe(true);
    expect(isTailnetIp("100.128.0.1")).toBe(false);
    expect(isTailnetIp("192.168.1.50")).toBe(false);
  });
});
