/**
 * The first start of a new version: its release notes in a dialog, once. A first run is not an
 * update and shows nothing. Settings › Messages can turn it off ("Say what's new after an
 * update"); What's new in Help always has the whole changelog.
 */
import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router";
import { Sparkles } from "lucide-react";
import changelog from "virtual:changelog";
import { Dialog } from "../components/Dialog";
import { ChangelogView } from "../components/ChangelogView";
import { parseChangelog, type Block } from "../lib/changelog";
import { WHATS_NEW_KEY, parseSeen, whatsNewState } from "../lib/whatsNew";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useSettings } from "../state/settings";
import { useTr } from "../state/lang";

/** `s` as a regular expression that matches exactly it. */
function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** The blocks under the changelog heading for `version` (up to the next heading of that level). */
export function releaseNotes(blocks: Block[], version: string): Block[] {
  const v = version.replace(/^v/, "");
  const start = blocks.findIndex((b) => b.kind === "heading" && b.level <= 2 && new RegExp(`(^|[^\\d.])v?${escapeRegExp(v)}([^\\d.]|$)`).test(b.text));
  if (start < 0) return [];
  const level = (blocks[start] as { level: number }).level;
  const end = blocks.findIndex((b, i) => i > start && b.kind === "heading" && b.level <= level);
  return blocks.slice(start + 1, end < 0 ? undefined : end);
}

export function WhatsNewOnLaunch() {
  const tr = useTr();
  const enabled = useSettings((s) => s.whatsNewNotice);
  const version = __APP_VERSION__;
  const [show, setShow] = useState(false);
  const notes = useMemo(() => releaseNotes(parseChangelog(changelog), version), [version]);

  useEffect(() => {
    const seen = parseSeen(safeGetItem(WHATS_NEW_KEY));
    const { next } = whatsNewState(seen, version, Date.now());
    // Said once: the next start says nothing.
    safeSetItem(WHATS_NEW_KEY, JSON.stringify({ ...next, dismissed: true }));
    setShow(!!seen && seen.version !== version);
  }, [version]);

  if (!enabled || !show || notes.length === 0) return null;
  return (
    <Dialog title={tr("whats_new_updated", { version })} onClose={() => setShow(false)}>
      <div className="flex max-h-[60vh] flex-col gap-3 overflow-y-auto" data-testid="whats-new-dialog">
        <ChangelogView blocks={notes} />
      </div>
      <div className="mt-4 flex justify-end">
        <Link
          to="/changelog"
          onClick={() => setShow(false)}
          className="inline-flex items-center gap-1.5 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Sparkles className="h-4 w-4" aria-hidden />
          {tr("whats_new_see")}
        </Link>
      </div>
    </Dialog>
  );
}
