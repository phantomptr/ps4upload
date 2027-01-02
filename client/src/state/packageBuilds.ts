/**
 * Package builds in Activity: a build started on Make package gets an Activity entry with Stop,
 * and the entry follows the engine's build until it ends, even with Make package closed and after
 * a reload of the page (the entry keeps the build's id). The latest status of each followed build
 * is kept here for the screen.
 */
import { create } from "zustand";
import { cancelPackageBuild, packageBuildStatus, type PackageBuild } from "../api/engine";
import { engineWords } from "../lib/errorText";
import { buildBytes, buildOutcome } from "../lib/packageBuild";
import { setStopper, useActivity } from "./activity";
import { tr } from "./lang";

const POLL_MS = 1000;
/** Failed checks in a row (about 3 minutes) before a followed build counts as lost. */
const MAX_POLL_FAILURES = 180;

interface BuildsState {
  /** The latest status of each build this app followed, by id. */
  byId: Record<string, PackageBuild>;
  put: (b: PackageBuild) => void;
}

export const usePackageBuilds = create<BuildsState>((set) => ({
  byId: {},
  put: (b) => set((s) => ({ byId: { ...s.byId, [b.id]: b } })),
}));

/** Entry id → build id. */
const followed = new Map<string, string>();
let polling = false;

/** The Activity entry's label for a build. */
function labelOf(b: PackageBuild): string {
  const name = b.output.split(/[\\/]/).pop() ?? b.output;
  return b.title ? `${b.title}${b.version ? ` ${b.version}` : ""}` : name;
}

/** Starts an Activity entry for a build just started, with Stop, and follows it. */
export function trackBuild(b: PackageBuild): string {
  usePackageBuilds.getState().put(b);
  const id = useActivity.getState().start("make_package", labelOf(b), {
    detail: b.output,
    ...buildBytes(b.progress, b.bytes),
  });
  follow(id, b.id);
  return id;
}

function follow(entryId: string, buildId: string): void {
  followed.set(entryId, buildId);
  // Kept with the entry, so a reload of the page follows it again.
  useActivity.setState((s) => ({
    entries: s.entries.map((e) => (e.id === entryId && e.outcome === "running" ? { ...e, build: buildId } : e)),
  }));
  setStopper(entryId, () => {
    void cancelPackageBuild(buildId).catch(() => {});
  });
  void pollLoop();
}

async function pollLoop(): Promise<void> {
  if (polling) return;
  polling = true;
  let failures = 0;
  try {
    while (followed.size > 0) {
      for (const [entryId, buildId] of [...followed]) {
        try {
          const b = await packageBuildStatus(buildId, { quiet: true });
          failures = 0;
          usePackageBuilds.getState().put(b);
          const { update, finish } = useActivity.getState();
          if (b.state === "running") {
            update(entryId, buildBytes(b.progress, b.bytes));
          } else {
            followed.delete(entryId);
            finish(entryId, buildOutcome(b.state), {
              ...buildBytes(b.state === "done" ? 1 : b.progress, b.bytes),
              ...(b.error ? { error: engineWords(tr, undefined, b.error) } : {}),
              detail: b.output,
            });
          }
        } catch (e) {
          // The engine forgot it (restarted): it ended there.
          const gone = e && typeof e === "object" && "reason" in e && (e as { reason?: string }).reason === "not_found";
          if (gone) {
            followed.delete(entryId);
            useActivity.getState().finish(entryId, "stopped", { errorKey: "activity_lost_engine" });
          } else if (++failures >= MAX_POLL_FAILURES) {
            for (const id of [...followed.keys()]) {
              followed.delete(id);
              useActivity.getState().finish(id, "failed", { errorKey: "activity_lost_engine" });
            }
          }
        }
      }
      if (followed.size > 0) await new Promise((r) => setTimeout(r, POLL_MS));
    }
  } finally {
    polling = false;
  }
}

/** Whether an Activity entry already follows this build. */
export function isBuildFollowed(buildId: string): boolean {
  for (const id of followed.values()) if (id === buildId) return true;
  return false;
}

// Entries still running from before a reload follow their builds again.
for (const e of useActivity.getState().entries) {
  if (e.outcome === "running" && e.build) follow(e.id, e.build);
}
