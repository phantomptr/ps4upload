// Packages a build wrote in full and never checked: the build, or the engine, stopped while the
// package was read back. The file is whole and still has its `.pkg.partial` name. Each one is
// offered its check here, which finishes it; nothing is built again, and nothing but the user's
// own Delete removes it.

import { useCallback, useEffect, useState } from "react";

import {
  deleteUncheckedPackage,
  listUncheckedPackages,
  type PackageBuild,
  type UncheckedPackage,
} from "../../api/engine";
import { Button } from "../../components/Button";
import { Callout } from "../../components/Callout";
import { errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { useTr } from "../../state/lang";

/** The folders to look in, each once: the output folder chosen, and the last build's. */
export function foldersToLook(outputDir: string, build: PackageBuild | null | undefined): string[] {
  const out: string[] = [];
  const add = (d: string) => {
    const t = d.trim();
    if (t && !out.includes(t)) out.push(t);
  };
  add(outputDir);
  if (build && !build.server && build.make === "pkg") {
    const cut = Math.max(build.output.lastIndexOf("/"), build.output.lastIndexOf("\\"));
    if (cut > 0) add(build.output.slice(0, cut));
  }
  return out;
}

export function UncheckedPackagesView(props: {
  packages: UncheckedPackage[];
  /** The path being deleted or asked about. */
  busy: string | null;
  confirming: string | null;
  error: string | null;
  onFinish: (path: string) => void;
  onAskDelete: (path: string | null) => void;
  onDelete: (path: string) => void;
}) {
  const tr = useTr();
  return (
    <>
      {props.packages.map((u) => (
        <Callout
          key={u.path}
          tone="warn"
          title={tr(
            "fpkg.unchecked.title",
            { path: u.path, size: formatBytes(u.bytes) },
            "This package was written in full ({size}) but never checked: {path}",
          )}
        >
          <div className="flex flex-col gap-2" data-testid="unchecked-package">
            <p className="text-sm">
              {tr(
                "fpkg.unchecked.body_v2",
                undefined,
                "The build stopped at its last step. Nothing has to be made again: check the package and it is finished.",
              )}
            </p>
            <div className="flex flex-wrap gap-2">
              <Button size="sm" variant="primary" disabled={!!props.busy} onClick={() => props.onFinish(u.path)}>
                {tr("fpkg.unchecked.finish", undefined, "Check and finish")}
              </Button>
              {props.confirming === u.path ? (
                <>
                  <Button size="sm" variant="danger" disabled={!!props.busy} onClick={() => props.onDelete(u.path)}>
                    {tr("fpkg.unchecked.delete_yes", undefined, "Yes, delete it")}
                  </Button>
                  <Button size="sm" disabled={!!props.busy} onClick={() => props.onAskDelete(null)}>
                    {tr("fpkg.unchecked.delete_no", undefined, "Keep it")}
                  </Button>
                </>
              ) : (
                <Button size="sm" disabled={!!props.busy} onClick={() => props.onAskDelete(u.path)}>
                  {tr("fpkg.unchecked.delete", undefined, "Delete it")}
                </Button>
              )}
            </div>
          </div>
        </Callout>
      ))}
      {props.error && (
        <p role="alert" className="text-sm text-[var(--color-bad)]" data-testid="unchecked-error">
          {props.error}
        </p>
      )}
    </>
  );
}

/** Looks in the folders whenever no build runs (on opening the screen, and after each build),
 *  and offers what it finds. */
export function UncheckedPackages({
  folders,
  workDir,
  running,
  onFinish,
}: {
  folders: string[];
  /** The work folder builds use: what they left there for these folders is offered too. */
  workDir?: string;
  /** A build runs: nothing is offered meanwhile. */
  running: boolean;
  /** Starts the check of one; resolves once it started (or failed to). */
  onFinish: (path: string) => Promise<void>;
}) {
  const tr = useTr();
  const [found, setFound] = useState<UncheckedPackage[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const key = folders.join("\n");
  const work = workDir?.trim() ?? "";

  const load = useCallback(async () => {
    const all: UncheckedPackage[] = [];
    for (const dir of key ? key.split("\n") : []) {
      for (const p of await listUncheckedPackages(dir, { quiet: true }, work || undefined).catch(() => [])) {
        if (!all.some((x) => x.path === p.path)) all.push(p);
      }
    }
    setFound(all);
  }, [key, work]);

  useEffect(() => {
    if (!running) void load();
  }, [load, running]);

  if (running || (found.length === 0 && !error)) return null;
  return (
    <UncheckedPackagesView
      packages={found}
      busy={busy}
      confirming={confirming}
      error={error}
      onAskDelete={setConfirming}
      onFinish={(path) => {
        setError(null);
        setBusy(path);
        void onFinish(path)
          .catch((e: unknown) => setError(errorText(tr, e)))
          .finally(() => {
            setBusy(null);
            // A check that ended at once (or one started) is not offered again.
            void load();
          });
      }}
      onDelete={(path) => {
        setBusy(path);
        setError(null);
        void deleteUncheckedPackage(path)
          .catch((e: unknown) => setError(errorText(tr, e)))
          .finally(() => {
            setBusy(null);
            setConfirming(null);
            void load();
          });
      }}
    />
  );
}
