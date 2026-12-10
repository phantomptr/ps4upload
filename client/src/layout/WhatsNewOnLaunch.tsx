/**
 * The first start of a new version: its release notes in a dialog, once, and those of every
 * release skipped since the version last seen (0.0.4 → 0.0.6 also shows 0.0.5). A first run is not an
 * update and shows nothing. Settings › Messages can turn it off ("Say what's new after an
 * update"); What's new in Help always has the whole changelog.
 */
import { useEffect, useMemo, useState } from "react";
import { ExternalLink, ScrollText, Sparkles } from "lucide-react";
import { Button } from "../components";
import { openExternal } from "../lib/desktop";
import { releasePageUrl } from "../components/settings/UpdateRow";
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

/** -1, 0 or 1 as version `a` is older, the same or newer than `b` (numbers by dots). */
export function compareVersions(a: string, b: string): number {
  const pa = a.replace(/^v/, "").split(".").map((n) => parseInt(n, 10) || 0);
  const pb = b.replace(/^v/, "").split(".").map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d) return d < 0 ? -1 : 1;
  }
  return 0;
}

/** The whole changelog on GitHub. */
const CHANGELOG_URL = "https://github.com/phantomptr/ps4upload/blob/main/CHANGELOG.md";

/** At most this many releases in one dialog; older ones are in the full changelog. */
export const NOTES_MAX = 5;

/** The release sections newer than `seen` up to `current`, newest first: `{version, blocks}`, and
 *  whether older ones were left out. */
export function notesSince(
  blocks: Block[],
  seen: string | null,
  current: string,
): { sections: { version: string; blocks: Block[] }[]; more: boolean } {
  const sections: { version: string; blocks: Block[] }[] = [];
  for (let i = 0; i < blocks.length; i++) {
    const b = blocks[i];
    if (b.kind !== "heading" || b.level !== 2) continue;
    const v = /(\d+\.\d+\.\d+)/.exec(b.text)?.[1];
    if (!v) continue;
    if (compareVersions(v, current) > 0) continue;
    if (seen && compareVersions(v, seen) <= 0) continue;
    if (!seen && compareVersions(v, current) !== 0) continue;
    sections.push({ version: v, blocks: releaseNotes(blocks, v) });
  }
  return { sections: sections.slice(0, NOTES_MAX), more: sections.length > NOTES_MAX };
}

export function WhatsNewOnLaunch() {
  const tr = useTr();
  const enabled = useSettings((s) => s.whatsNewNotice);
  const version = __APP_VERSION__;
  const [seenBefore, setSeenBefore] = useState<string | null>(null);
  const [show, setShow] = useState(false);
  const all = useMemo(() => parseChangelog(changelog), []);

  useEffect(() => {
    const seen = parseSeen(safeGetItem(WHATS_NEW_KEY));
    const { next } = whatsNewState(seen, version, Date.now());
    // Said once: the next start says nothing.
    safeSetItem(WHATS_NEW_KEY, JSON.stringify({ ...next, dismissed: true }));
    setSeenBefore(seen?.version ?? null);
    setShow(!!seen && seen.version !== version);
  }, [version]);
  const { sections, more } = useMemo(() => notesSince(all, seenBefore, version), [all, seenBefore, version]);

  if (!enabled || !show || sections.length === 0) return null;
  const several = sections.length > 1;
  return (
    <Dialog
      wide
      titleIcon={<Sparkles className="h-4 w-4 text-[var(--color-accent-bright)]" aria-hidden />}
      title={several && seenBefore ? tr("whats_new_since", { version: seenBefore }) : tr("whats_new_in", { version })}
      onClose={() => setShow(false)}
      footer={
        <>
          {(more || several) && (
            <Button
              size="sm"
              variant="ghost"
              leftIcon={<ScrollText className="h-3.5 w-3.5" aria-hidden />}
              onClick={() => void openExternal(CHANGELOG_URL)}
            >
              {tr("whats_new_full_changelog")}
            </Button>
          )}
          <Button
            size="sm"
            variant="ghost"
            leftIcon={<ExternalLink className="h-3.5 w-3.5" aria-hidden />}
            onClick={() => void openExternal(releasePageUrl(version))}
          >
            {tr("whats_new_view_github")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4 text-sm" data-testid="whats-new-dialog">
        {sections.map((sec) => (
          <section key={sec.version} className="flex flex-col gap-2">
            {several && <h3 className="text-sm font-semibold">v{sec.version}</h3>}
            <ChangelogView blocks={sec.blocks} />
          </section>
        ))}
      </div>
    </Dialog>
  );
}
