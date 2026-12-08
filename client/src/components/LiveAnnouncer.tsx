import { useEffect, useState } from "react";
import type { ActivityEntry } from "../lib/activity";
import { onActivityFinished } from "../state/activity";
import { useAccessibility } from "../state/accessibility";
import { useTr, type Translator } from "../state/lang";
import { toastFor } from "../state/toasts";
import { useSettings } from "../state/settings";

/** What a screen reader hears when a job ends, or null: a job that gets a message in the corner
 *  is already read out from there (its role is status or alert). */
export function announcementFor(
  entry: ActivityEntry,
  enabled: boolean,
  toastShown: boolean,
  tr: Translator,
): string | null {
  if (!enabled || toastShown || entry.outcome === "running") return null;
  const what = tr(`activity_kind_${entry.kind}`);
  const key =
    entry.outcome === "done" ? "announce_done" : entry.outcome === "failed" ? "announce_failed" : "announce_stopped";
  return tr(key, { what, name: entry.label || what });
}

/** A hidden live region that reads out each job's result (Settings › Accessibility). */
export function LiveAnnouncer() {
  const tr = useTr();
  const [text, setText] = useState("");
  useEffect(
    () =>
      onActivityFinished((entry) => {
        const toastShown = toastFor(entry, useSettings.getState().toasts) !== null;
        const said = announcementFor(entry, useAccessibility.getState().announce, toastShown, tr);
        if (!said) return;
        // Cleared first, so the same words twice in a row are read twice.
        setText("");
        window.setTimeout(() => setText(said), 50);
      }),
    [tr],
  );
  return (
    <div role="status" aria-live="polite" aria-atomic="true" className="sr-only" data-testid="live-announcer">
      {text}
    </div>
  );
}
