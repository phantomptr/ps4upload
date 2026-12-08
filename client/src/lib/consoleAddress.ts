/**
 * A PS4's address as typed by a person: an IPv4 address ("192.168.1.50") or a host name
 * ("ps4.local"). Spaces around it, a pasted "http://" and a trailing "/" are dropped. A port is
 * not part of it: the engine knows the helper's and the loader's ports.
 */

const IPV4 = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/;
const HOST_LABEL = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/;

export type AddressCheck =
  | { ok: true; addr: string }
  | { ok: false; reason: "empty" | "invalid" };

export function checkConsoleAddress(input: string): AddressCheck {
  const s = input
    .trim()
    .replace(/^https?:\/\//i, "")
    .replace(/\/+$/, "");
  if (!s) return { ok: false, reason: "empty" };
  const v4 = IPV4.exec(s);
  if (v4) {
    const octets = v4.slice(1).map(Number);
    if (octets.some((n) => n > 255)) return { ok: false, reason: "invalid" };
    // 0.0.0.0 and 255.255.255.255 are never one console.
    if (s === "0.0.0.0" || s === "255.255.255.255") return { ok: false, reason: "invalid" };
    // "192.168.001.050" is read as written by some tools and as octal by others: keep it plain.
    return { ok: true, addr: octets.join(".") };
  }
  // All digits and dots but not four numbers: a mistyped address, not a host name.
  if (/^[\d.]+$/.test(s)) return { ok: false, reason: "invalid" };
  if (s.length > 253) return { ok: false, reason: "invalid" };
  const labels = s.replace(/\.$/, "").split(".");
  if (labels.every((l) => HOST_LABEL.test(l))) return { ok: true, addr: s.replace(/\.$/, "").toLowerCase() };
  return { ok: false, reason: "invalid" };
}
