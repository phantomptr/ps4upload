import { useState } from "react";
import { Copy, Sparkles, X } from "lucide-react";

import type { EngineUpdate } from "../api/engine";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { ReleaseNotesBody } from "../components/ReleaseNotes";
import { useTr } from "../state/lang";
import { useWebUpdateStore, webUpdateWaiting } from "../state/webUpdate";

/** What a Docker user runs to update, in the folder of their compose file. Pulling leaves the
 *  replaced image behind, so the last step removes this app's images that no container uses; the
 *  label filter keeps it away from every other image on the machine. */
export const DOCKER_UPDATE_COMMAND =
  "docker compose pull && docker compose up -d && docker image prune -af --filter label=org.opencontainers.image.source=https://github.com/phantomptr/ps4upload";

/** How to update where the engine runs: pull the new image, or update the app on that computer. */
export function WebUpdateSteps({ update }: { update: EngineUpdate | null }) {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex flex-col gap-3 text-sm">
      {!!update?.friends.length && (
        <p className="text-[var(--color-warn)]" data-testid="web-update-friends">
          {tr("web_update_friends", { who: update.friends.join(", ") })}
        </p>
      )}
      <div className="rounded-[var(--radius-card)] border border-[var(--color-border)] p-3">
        {update?.docker ? (
          <>
            <p className="mb-2">{tr("web_update_how_docker")}</p>
            <div className="flex items-center gap-2">
              <code dir="ltr" className="min-w-0 flex-1 overflow-x-auto rounded bg-[var(--color-surface-2)] px-2 py-1 font-mono text-xs">
                {DOCKER_UPDATE_COMMAND}
              </code>
              <Button
                size="sm"
                variant="ghost"
                leftIcon={<Copy className="h-3.5 w-3.5" aria-hidden />}
                onClick={() =>
                  void navigator.clipboard.writeText(DOCKER_UPDATE_COMMAND).then(
                    () => setCopied(true),
                    () => {},
                  )
                }
              >
                {copied ? "✓" : tr("mcp_copy")}
              </Button>
            </div>
          </>
        ) : (
          <p>{tr("web_update_how_app")}</p>
        )}
      </div>
    </div>
  );
}

/** How to update, with the release's notes: Details in the web UI. */
export function WebUpdateHowTo({ version, update, onClose }: { version: string; update: EngineUpdate | null; onClose: () => void }) {
  const tr = useTr();
  return (
    <Dialog wide title={tr("whats_new_in", { version })} onClose={onClose}>
      <div className="flex flex-col gap-4">
        <WebUpdateSteps update={update} />
        {update?.latest === version && <ReleaseNotesBody version={version} notes={update.notes} />}
      </div>
    </Dialog>
  );
}

/** The update row at the top of Settings in a browser: the page can't install, so it says what is
 *  new and how to update where the engine runs. */
export function WebUpdateRow() {
  const tr = useTr();
  const update = useWebUpdateStore((s) => s.update);
  const version = useWebUpdateStore(webUpdateWaiting);
  const dismiss = useWebUpdateStore((s) => s.dismiss);
  const [showNotes, setShowNotes] = useState(false);
  if (!version) return null;
  return (
    <div
      data-testid="settings-update-row"
      className="flex items-center gap-3 rounded-[var(--radius-card)] border border-[color-mix(in_srgb,var(--color-accent)_35%,transparent)] bg-[var(--color-accent-soft)] px-4 py-2 text-sm"
    >
      <Sparkles size={15} aria-hidden className="shrink-0 text-[var(--color-accent)]" />
      <span className="min-w-0 flex-1 truncate">
        <span className="font-medium">{tr("update_toast_title")}</span>
        <span className="text-[var(--color-muted)]"> — v{version}</span>
      </span>
      <button type="button" onClick={() => setShowNotes(true)} className="shrink-0 rounded px-2 py-1 text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]">
        {tr("update_toast_details")}
      </button>
      <button
        type="button"
        aria-label={tr("dismiss")}
        onClick={() => dismiss(version)}
        className="shrink-0 rounded-full p-1.5 text-[var(--color-muted)] hover:text-[var(--color-text)]"
      >
        <X size={14} aria-hidden />
      </button>
      {showNotes && <WebUpdateHowTo version={version} update={update} onClose={() => setShowNotes(false)} />}
    </div>
  );
}
