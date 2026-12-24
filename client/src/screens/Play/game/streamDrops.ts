import { create } from "zustand";

import { stageFiles } from "../../../lib/browserUpload";
import { explainError, plainText } from "../../../lib/errorText";
import { isPackagePath } from "../../../lib/install";
import { isInstallPath } from "../../../lib/pkgParts";
import { trStatic } from "../../../lib/trStatic";
import { useInstallQueue } from "../../../state/installQueue";
import { tr } from "../../../state/lang";
import { useRemotePlayStore } from "../../../state/remotePlay";
import { useRpQualityStore } from "../../../state/rpQuality";
import { pushNotice } from "../../../state/toasts";

/** A package dropped on the stream: a path on this computer (the desktop app) or a file the
 *  browser holds (the web UI). */
export interface DroppedPackage {
  id: number;
  name: string;
  /** The console it goes to (the streamed one). */
  host: string;
  path?: string;
  file?: File;
}

interface State {
  /** Dropped and not decided yet: the drop dialog shows these. */
  asking: DroppedPackage[];
  /** To install when the stream ends. */
  held: DroppedPackage[];
  drop: (items: Omit<DroppedPackage, "id">[]) => void;
  /** The dialog's answer for everything it asked about. */
  decide: (when: "later" | "now" | "cancel") => void;
}

let nextId = 1;

/** Put one package on its console's install list, the same way the Install screen does. */
export async function installDropped(p: DroppedPackage): Promise<void> {
  const add = (path: string) => useInstallQueue.getState().add(p.host, "computer", [path]);
  if (p.path) return add(p.path);
  if (!p.file) return;
  // The browser's file goes to the engine first (it cannot read the browser's disk).
  try {
    const staged = await stageFiles([p.file], () => {});
    for (const path of staged.paths) add(path);
  } catch (e) {
    pushNotice("critical", `${trStatic("rp_drop_failed", "The install didn't complete.")} ${p.name}: ${plainText(tr, explainError(e))}`);
  }
}

export const useStreamDrops = create<State>((set, get) => ({
  asking: [],
  held: [],
  drop: (items) => {
    // One the browser hands over comes alone: without the other parts of its set.
    const pkgs = items.filter((x) => (x.path ? isInstallPath(x.path) : isPackagePath(x.name)));
    if (!pkgs.length) {
      pushNotice("info", trStatic("rp_drop_not_pkg", "Only .pkg install packages can be dropped on the stream."));
      return;
    }
    set((s) => ({ asking: [...s.asking, ...pkgs.map((x) => ({ ...x, id: nextId++ }))] }));
  },
  decide: (when) => {
    const items = get().asking;
    set({ asking: [] });
    if (when === "cancel" || !items.length) return;
    if (when === "later") {
      set((s) => ({ held: [...s.held, ...items] }));
      return;
    }
    for (const p of items) void installDropped(p);
  },
}));

/** The stream ended: what was held for then is installed now. */
export function flushHeldDrops(): void {
  const held = useStreamDrops.getState().held;
  if (!held.length) return;
  useStreamDrops.setState({ held: [] });
  pushNotice(
    "info",
    `${trStatic("rp_drop_flushing", "The stream ended: installing what you dropped on it.")} ${held.map((p) => p.name).join(", ")}`,
  );
  for (const p of held) void installDropped(p);
}

// Held packages wait for the stream's end, wherever the app is then (not only on its screen).
useRemotePlayStore.subscribe((s, prev) => {
  const ended = (prev.stream && !s.stream) || (s.phase === "ended" && prev.phase !== "ended");
  // A restart with other settings is not the end: the stream is back in a moment.
  if (ended && !useRpQualityStore.getState().switching) flushHeldDrops();
});

// That restart called off, or failed: nothing is streaming now.
useRpQualityStore.subscribe((s, prev) => {
  if (prev.switching && !s.switching && !useRemotePlayStore.getState().stream) flushHeldDrops();
});
