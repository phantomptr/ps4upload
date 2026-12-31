import { describe, expect, it } from "vitest";
import { EngineError, type SourceForm, type SourceTest } from "../api/engine";
import { connectPlace, type Allowed, type PlaceInput } from "./placeConnect";
import { placeById, readAddress, type PlaceId } from "./places";

const said = (reason: string, error = reason, hostKey = ""): SourceTest => ({ ok: false, error, reason, hint: "", hostKey });
const OK: SourceTest = { ok: true, error: "", reason: "", hint: "", hostKey: "" };
const AWAY = said("source_unreachable");
const NONE: Allowed = { keys: {}, clear: [] };

function input(id: PlaceId, address: string, more: Partial<PlaceInput> = {}): PlaceInput {
  return { place: placeById(id), address: readAddress(address), share: "", user: "me", password: "pw", name: "", ...more };
}

/** A place that answers as told; everything else there is off. */
function there(answers: Partial<Record<string, SourceTest | ((f: SourceForm) => SourceTest)>>, shares: string[] | EngineError = AWAY_ERROR) {
  const asked: string[] = [];
  const sent: SourceForm[] = [];
  return {
    asked,
    sent,
    api: {
      test: async (f: SourceForm) => {
        asked.push(f.protocol);
        sent.push(f);
        const a = answers[f.protocol] ?? AWAY;
        return typeof a === "function" ? a(f) : a;
      },
      shares: async (f: SourceForm) => {
        asked.push("shares");
        sent.push(f);
        if (shares instanceof EngineError) throw shares;
        return shares;
      },
    },
  };
}
const AWAY_ERROR = new EngineError("http", "no answer", 502, "source_unreachable");

describe("Connect without a protocol", () => {
  it("goes on until one answers, at the typed address only", async () => {
    const t = there({ sftp: OK });
    const r = await connectPlace(input("synology", "nas"), t.api, { allowed: NONE });
    expect(t.asked).toEqual(["shares", "sftp"]);
    expect(r).toMatchObject({ kind: "ok", form: { protocol: "sftp", host: "nas", port: 22, name: "nas", fromRoot: true } });
    expect(new Set(t.sent.map((f) => f.host))).toEqual(new Set(["nas"]));
  });

  it("asks which shared folder, and takes the only one there is", async () => {
    const many = there({ smb: OK }, ["Media", "Games"]);
    expect(await connectPlace(input("nas", "nas"), many.api, { allowed: NONE })).toEqual({ kind: "shares", at: 0, shares: ["Media", "Games"], missing: "" });
    const one = there({ smb: OK }, ["Games"]);
    expect(await connectPlace(input("nas", "nas"), one.api, { allowed: NONE })).toMatchObject({ kind: "ok", form: { protocol: "smb", share: "Games" } });
    const inside = there({ smb: OK });
    const r = await connectPlace(input("nas", "\\\\nas\\Media\\Games\\PS4"), inside.api, { allowed: NONE });
    expect(r).toMatchObject({ kind: "ok", form: { share: "Media", startPath: "/Games/PS4" } });
    expect(inside.asked).toEqual(["smb"]);
    const wrong = there({ smb: said("not_found", "No share named 'Gmes' on this server (STATUS_BAD_NETWORK_NAME).") }, ["Games"]);
    expect(await connectPlace(input("nas", "nas", { share: "Gmes" }), wrong.api, { allowed: NONE })).toEqual({ kind: "shares", at: 0, shares: ["Games"], missing: "Gmes" });
  });

  it("sends a refused password nowhere else", async () => {
    const smb = there({ sftp: OK, ftps: OK }, new EngineError("http", "no", 502, "source_auth"));
    expect(await connectPlace(input("synology", "nas"), smb.api, { allowed: NONE })).toEqual({ kind: "auth", protocol: "smb" });
    expect(smb.asked).toEqual(["shares"]);
    const ssh = there({ sftp: said("source_auth"), ftps: OK });
    expect(await connectPlace(input("synology", "nas"), ssh.api, { allowed: NONE })).toEqual({ kind: "auth", protocol: "sftp" });
    expect(ssh.asked).toEqual(["shares", "sftp"]);
  });

  it("stops at a key nobody trusted yet, and goes on from there with it", async () => {
    const t = there({ sftp: (f) => (f.hostKey === "SHA256:abc" ? OK : said("source_host_key", "unknown", "SHA256:abc")) });
    const first = await connectPlace(input("nas", "nas"), t.api, { allowed: NONE });
    expect(first).toEqual({ kind: "key", at: 1, protocol: "sftp", fingerprint: "SHA256:abc", changed: false });
    const then = await connectPlace(input("nas", "nas"), t.api, { from: 1, allowed: { keys: { sftp: "SHA256:abc" }, clear: [] } });
    expect(then).toMatchObject({ kind: "ok", form: { hostKey: "SHA256:abc" } });
    expect(t.asked).toEqual(["shares", "sftp", "sftp"]);
    // Trusted for SFTP only.
    expect(t.sent.filter((f) => f.protocol !== "sftp").every((f) => !f.hostKey)).toBe(true);
  });

  it("sends a password unencrypted only when told to", async () => {
    const t = there({ ftps: said("source_error", "TLS: 502"), ftp: OK });
    const phone = input("phone", "ftp://192.168.1.30:2121");
    expect(await connectPlace(phone, t.api, { allowed: NONE })).toEqual({ kind: "clear", at: 1, protocol: "ftp" });
    expect(t.asked).toEqual(["ftps"]);
    const yes = await connectPlace(phone, t.api, { from: 1, allowed: { keys: {}, clear: ["ftp"] } });
    expect(yes).toMatchObject({ kind: "ok", form: { protocol: "ftp", port: 2121 } });
    // A guest has no password to give away.
    const guest = there({ ftp: OK });
    expect(await connectPlace({ ...phone, user: "", password: "" }, guest.api, { allowed: NONE })).toMatchObject({ kind: "ok" });
  });

  it("says what was tried when nothing answered, and that SFTP needs a name", async () => {
    const t = there({});
    const guest = { user: "", password: "" };
    expect(await connectPlace(input("mac", "mac.local", guest), t.api, { allowed: NONE })).toEqual({ kind: "silent", tried: ["smb"], user: true });
    expect(t.asked).toEqual(["shares"]);
    expect(await connectPlace(input("windows", "pc"), there({}).api, { allowed: NONE })).toEqual({ kind: "silent", tried: ["smb"], user: false });
    const late = there({}, new EngineError("timeout", "no answer in time"));
    expect(await connectPlace(input("windows", "pc"), late.api, { allowed: NONE })).toMatchObject({ kind: "silent" });
  });

  it("does not go through every protocol for a name that leads nowhere", async () => {
    const lost = there({}, new EngineError("http", "Can't reach nsa:445: failed to lookup address information", 502, "source_unreachable"));
    expect(await connectPlace(input("synology", "nsa"), lost.api, { allowed: NONE })).toEqual({ kind: "name" });
    expect(lost.asked).toEqual(["shares"]);
  });

  it("tells what went wrong at the one that answered", async () => {
    const t = there({ sftp: said("source_error", "the server has no SFTP") });
    expect(await connectPlace(input("linux", "box"), t.api, { allowed: NONE })).toMatchObject({ kind: "problem", protocol: "sftp" });
    expect(t.asked).toEqual(["sftp", "shares"]);
    const folder = there({ sftp: said("not_found", "/srv/gmaes not found"), smb: OK });
    expect(await connectPlace(input("linux", "sftp://box/srv/gmaes"), folder.api, { allowed: NONE })).toMatchObject({ kind: "problem", protocol: "sftp" });
  });

  it("ends when it is cancelled, and passes on what is no answer of the place", async () => {
    const t = there({ sftp: OK });
    let stop = false;
    const r = await connectPlace(input("nas", "nas"), t.api, { allowed: NONE, stopped: () => stop, onTry: () => (stop = true) });
    expect(r).toEqual({ kind: "stopped" });
    expect(t.asked).toEqual(["shares"]);
    const down = there({}, new EngineError("unreachable", "the engine is off"));
    await expect(connectPlace(input("nas", "nas"), down.api, { allowed: NONE })).rejects.toThrow("the engine is off");
  });
});
