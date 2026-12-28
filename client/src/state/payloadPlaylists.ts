/**
 * The payload playlists kept on this computer (Payloads › Send payload), and starting one.
 * state/payloadPlaylist.ts runs it; lib/playlists.ts is the pure part.
 */
import { create } from "zustand";
import { listProcesses } from "../api/engine";
import { logAction } from "../lib/appLog";
import { registerSettingReload } from "../lib/liveSettings";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { docFromOld, EMPTY_DOC, mayAutoSend, parseDoc, type AutoLoader, type Playlist, type PlaylistDoc, stepPort } from "../lib/playlists";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { sendPayload } from "../screens/Payloads/usePayloadSend";
import { tr } from "./lang";
import { runPlaylist, type PlaylistEnd } from "./payloadPlaylist";

export const PLAYLISTS_KEY = "ps4upload.payloads.playlists.v2";
/** The one playlist of 0.0.15 and before. */
const OLD_KEY = "ps4upload.payloads.playlist.v1";

export function newPlaylistId(): string {
  return Math.random().toString(16).slice(2, 10) + Date.now().toString(16);
}

function load(): PlaylistDoc {
  // The old one's id is always the same: read again before anything is saved, it is the same list.
  return parseDoc(safeGetItem(PLAYLISTS_KEY)) ?? docFromOld(safeGetItem(OLD_KEY), tr("playlist_default_name"), "first") ?? EMPTY_DOC;
}

interface State extends PlaylistDoc {
  /** Changes the list: `f` gets it and answers the new one. */
  change: (f: (playlists: Playlist[]) => Playlist[]) => void;
  /** Changes one playlist. */
  patch: (id: string, patch: Partial<Playlist> | ((p: Playlist) => Partial<Playlist>)) => void;
  /** An empty playlist; its id. */
  create: (name: string, paths?: readonly string[]) => string;
  setAutoLoader: (patch: Partial<AutoLoader>) => void;
}

export const usePayloadPlaylists = create<State>((set, get) => {
  const keep = (next: Partial<PlaylistDoc>) => {
    const doc = { playlists: get().playlists, autoLoader: get().autoLoader, ...next };
    safeSetItem(PLAYLISTS_KEY, JSON.stringify(doc));
    set(doc);
  };
  const change: State["change"] = (f) => {
    const playlists = f(get().playlists);
    const { autoLoader } = get();
    const gone = autoLoader.playlistId !== null && !playlists.some((p) => p.id === autoLoader.playlistId);
    keep({ playlists, autoLoader: gone ? { ...autoLoader, playlistId: null } : autoLoader });
  };
  return {
    ...load(),
    change,
    patch: (id, patch) =>
      change((list) => list.map((p) => (p.id === id ? { ...p, ...(typeof patch === "function" ? patch(p) : patch) } : p))),
    create: (name, paths = []) => {
      const id = newPlaylistId();
      change((list) => [...list, { id, name, steps: paths.map((path) => ({ path, sleepMs: 0 })), continueOnFailure: false }]);
      return id;
    },
    setAutoLoader: (patch) => keep({ autoLoader: { ...get().autoLoader, ...patch } }),
  };
});

// Changed in another browser of the same engine (lib/sharedPrefs).
registerSettingReload([PLAYLISTS_KEY, OLD_KEY], () => usePayloadPlaylists.setState(load()));

/** Runs one of the playlists on a PS4. `auto`: nobody pressed for it, so what already runs there,
 *  and a homebrew enabler, are not sent (lib/playlists mayAutoSend). Null when there is nothing to
 *  send, or one runs there already. */
export async function startPlaylist(addr: string, id: string, opts: { auto?: boolean } = {}): Promise<PlaylistEnd | null> {
  const p = usePayloadPlaylists.getState().playlists.find((x) => x.id === id);
  if (!p || p.steps.length === 0) return null;
  let steps = p.steps;
  if (opts.auto) {
    // A helper that does not run yet can't say what does.
    const running = await listProcesses(addr, { quiet: true }).then(
      (l) => l.map((x) => x.name),
      () => [],
    );
    steps = steps.filter((s) => mayAutoSend(s.path, running));
  }
  if (steps.length === 0) return null;
  usePayloadPlaylists.getState().patch(id, { lastRunAt: Date.now() });
  logAction(`payloads: playlist of ${steps.length}${opts.auto ? " by itself" : ""}`);
  const port = usePayloadsStore.getState().ports[addr] ?? ELF_LOADER_PORT;
  return runPlaylist({
    addr,
    id,
    steps,
    continueOnFailure: p.continueOnFailure,
    label: p.name,
    send: async (s) => {
      const r = await sendPayload(tr, addr, stepPort(s, port), s.path);
      return r === null ? tr("err_busy") : r.ok ? null : r.text;
    },
  });
}
