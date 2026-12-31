// Connect for a place whose protocol nobody named: each protocol that fits is tried at the typed
// address, one after the other, until one works or says something only the person can answer.
//
// - Only that address, one port for each protocol: nothing is looked for on the network.
// - A user name and password that one protocol refused go to no other: a NAS that counts failed
//   sign-ins locks the person out.
// - A server's key or certificate that is not known yet is asked about before a password is sent.
// - A password goes over an unencrypted protocol only when the person says so.

import { EngineError, type ServerProtocol, type SourceForm, type SourceTest } from "../api/engine";
import { isClear, startFolder, waysTo, type Address, type Place, type Way } from "./places";

export interface PlaceInput {
  place: Place;
  address: Address;
  /** SMB: the shared folder, and folders inside it. "" to be asked. */
  share: string;
  user: string;
  password: string;
  name: string;
}

export interface PlaceApi {
  test: (form: SourceForm) => Promise<SourceTest>;
  shares: (form: SourceForm) => Promise<string[]>;
}

export interface Allowed {
  /** The keys the person trusted, by protocol. */
  keys: Partial<Record<ServerProtocol, string>>;
  /** The unencrypted protocols the password may go over. */
  clear: readonly ServerProtocol[];
}

export type Outcome =
  | { kind: "ok"; form: SourceForm }
  /** SMB works: which of its shared folders? `missing`: the one typed is not there. */
  | { kind: "shares"; at: number; shares: string[]; missing: string }
  | { kind: "key"; at: number; protocol: ServerProtocol; fingerprint: string; changed: boolean }
  | { kind: "auth"; protocol: ServerProtocol }
  | { kind: "clear"; at: number; protocol: ServerProtocol }
  /** The name leads nowhere: no protocol would. */
  | { kind: "name" }
  | { kind: "problem"; protocol: ServerProtocol; result: SourceTest }
  /** `user`: what is left to try needs a user name. */
  | { kind: "silent"; tried: ServerProtocol[]; user: boolean }
  | { kind: "stopped" };

/** The way `way` into the place, as the engine takes it. */
export function formFor(input: PlaceInput, way: Way, keys: Allowed["keys"] = {}): SourceForm {
  const { address: a, place } = input;
  const smb = way.protocol === "smb";
  const typed = (input.share.trim() || (a.scheme === "smb" || a.scheme === "cifs" ? a.path : "")).split(/[\\/]+/).filter(Boolean);
  const files = way.protocol === "sftp" || way.protocol === "ftp" || way.protocol === "ftps";
  return {
    name: input.name.trim() || a.host,
    protocol: way.protocol,
    host: a.host,
    port: way.port,
    share: smb ? (typed[0] ?? "") : "",
    user: input.user.trim(),
    password: input.user.trim() ? input.password : "",
    startPath: smb ? (typed.length > 1 ? `/${typed.slice(1).join("/")}` : "") : startFolder(place, way, a, input.user.trim()),
    // As an SSH or FTP client shows it: a folder in the address is the server's own.
    fromRoot: files,
    hostKey: keys[way.protocol],
  };
}

const failure = (e: unknown): SourceTest => {
  if (!(e instanceof EngineError)) throw e;
  // The engine took too long over it: the server did.
  if (e.kind === "timeout") return { ok: false, error: e.message, reason: "source_unreachable", hint: "", hostKey: "" };
  if (e.kind !== "http") throw e;
  return { ok: false, error: e.message, reason: e.reason ?? "", hint: "", hostKey: "" };
};

const noSuchShare = (r: SourceTest) => /bad_network_name|no share named/i.test(r.error);
const noSuchName = (r: SourceTest) =>
  r.reason === "source_unreachable" && /failed to lookup|name or service|nodename nor servname|no such host|could not resolve/i.test(r.error);

/** One way. SMB without a shared folder asks for the list of them first, with the same sign-in. */
async function tryWay(input: PlaceInput, way: Way, at: number, api: PlaceApi, allowed: Allowed, stopped: () => boolean): Promise<Outcome | SourceTest> {
  let form = formFor(input, way, allowed.keys);
  if (way.protocol !== "smb") {
    const r = await api.test(form).catch(failure);
    return r.ok ? { kind: "ok", form } : r;
  }
  let missing = "";
  if (form.share) {
    const r = await api.test(form).catch(failure);
    if (r.ok) return { kind: "ok", form };
    if (!noSuchShare(r)) return r;
    missing = form.share;
    if (stopped()) return { kind: "stopped" };
  }
  let shares: string[];
  try {
    shares = await api.shares({ ...form, share: "", startPath: "" });
  } catch (e) {
    const r = failure(e);
    if (missing || r.reason === "source_error" || r.reason === "source_refused") return { kind: "shares", at, shares: [], missing };
    return r;
  }
  if (missing || shares.length !== 1) return { kind: "shares", at, shares, missing };
  if (stopped()) return { kind: "stopped" };
  form = { ...form, share: shares[0] };
  const r = await api.test(form).catch(failure);
  return r.ok ? { kind: "ok", form } : r;
}

/** Tries the ways into the place from the `from`th on (after a question about that one). */
export async function connectPlace(
  input: PlaceInput,
  api: PlaceApi,
  o: { from?: number; allowed: Allowed; stopped?: () => boolean; onTry?: (p: ServerProtocol) => void },
): Promise<Outcome> {
  const ways = waysTo(input.place, input.address);
  const stopped = o.stopped ?? (() => false);
  const user = input.user.trim() !== "";
  const tried: ServerProtocol[] = [];
  let skipped = false;
  let first: { protocol: ServerProtocol; result: SourceTest } | null = null;
  for (const [at, way] of ways.entries()) {
    const { protocol } = way;
    tried.push(protocol);
    if (at < (o.from ?? 0)) continue;
    // Nobody signs in to these without a name.
    if (!user && protocol === "sftp") {
      skipped = true;
      tried.pop();
      continue;
    }
    if (isClear(protocol) && user && input.password && !o.allowed.clear.includes(protocol)) return { kind: "clear", at, protocol };
    if (stopped()) return { kind: "stopped" };
    o.onTry?.(protocol);
    const r = await tryWay(input, way, at, api, o.allowed, stopped);
    if (stopped()) return { kind: "stopped" };
    if ("kind" in r) return r;
    if (r.hostKey) return { kind: "key", at, protocol, fingerprint: r.hostKey, changed: /changed/i.test(r.error) };
    if (r.reason === "source_auth") return { kind: "auth", protocol };
    if (noSuchName(r)) return { kind: "name" };
    if (r.reason === "source_unreachable") continue;
    // SMB said something, or the folder in the address is not there: the right way in, and more
    // protocols would only hide what is wrong.
    if (protocol === "smb" || (r.reason === "not_found" && input.address.path !== "")) return { kind: "problem", protocol, result: r };
    first ??= { protocol, result: r };
  }
  return first ? { kind: "problem", ...first } : { kind: "silent", tried, user: skipped };
}
