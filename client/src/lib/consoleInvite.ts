// Invite links: a QR code or link that adds a PS4 to another device's PS4Upload. The link
// carries only how to reach the PS4 (its home and Tailscale addresses) and its name; nothing in it
// lets anyone in. The PS4 lets the new device in the way it always does: with "Ask before a new
// device can connect" on, the device asks, and a device that uses the PS4 answers Allow.

/** What an invite link carries. */
export interface Invite {
  /** The PS4's name on the inviting device. */
  name: string;
  /** Its home address, when known. */
  home: string | null;
  /** Its Tailscale address, when it is on Tailscale. */
  tailnet: string | null;
}

/** Tailscale's addresses: 100.64.0.0/10. */
export function isTailnetIp(addr: string): boolean {
  const m = /^100\.(\d{1,3})\./.exec(addr.trim());
  if (!m) return false;
  const b = Number(m[1]);
  return b >= 64 && b <= 127;
}

/** A ps4upload://console link (a QR code, or pasted), which this app opens at Connection. */
export function inviteLink(inv: Invite): string {
  const q = new URLSearchParams();
  q.set("n", inv.name);
  if (inv.home) q.set("h", inv.home);
  if (inv.tailnet) q.set("t", inv.tailnet);
  return `ps4upload://console?${q}`;
}

const ADDR = /^[A-Za-z0-9.:[\]-]{1,253}$/;

/** The invite in a link, or null for anything else. Pasted text may carry spaces around it. */
export function parseInvite(text: string): Invite | null {
  let u: URL;
  try {
    u = new URL(text.trim());
  } catch {
    return null;
  }
  if (u.protocol !== "ps4upload:") return null;
  const what = (u.host || u.pathname.replace(/^\/+/, "")).replace(/\/+$/, "").toLowerCase();
  if (what !== "console") return null;
  const addr = (v: string | null) => {
    const s = (v ?? "").trim();
    return s && ADDR.test(s) ? s : null;
  };
  const inv: Invite = {
    name: (u.searchParams.get("n") ?? "").trim().slice(0, 40),
    home: addr(u.searchParams.get("h")),
    tailnet: addr(u.searchParams.get("t")),
  };
  return inv.home || inv.tailnet ? inv : null;
}

/** The address to add an invite's PS4 by: its home address, else its Tailscale one. */
export function inviteAddr(inv: Invite): string {
  return inv.home ?? inv.tailnet ?? "";
}
