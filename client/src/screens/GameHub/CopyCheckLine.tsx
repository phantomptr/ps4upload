/** A copy's check, under its row: progress while it runs, then what was found. */
import { X } from "lucide-react";
import type { CopyCheck } from "../../api/collection";
import { engineWords } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { formatNumber } from "../../lib/formatDate";
import { cancelCopyChecks, checkPercent, useCopyCheck } from "../../state/copyChecks";
import { useTr, type Translator } from "../../state/lang";

/** The size of one block a check counts. */
const BLOCK = 0x1_0000;

export function CopyCheckLine({ path }: { path: string }) {
  const tr = useTr();
  const c = useCopyCheck(path);
  if (!c) return null;
  const line = "mt-1 text-xs";
  if (c.state === "queued" || c.state === "running") {
    const pct = c.state === "running" ? checkPercent(c) : null;
    return (
      <div className={`${line} flex items-center gap-2 text-[var(--color-muted)]`} data-testid="copy-check">
        <span>
          {c.state === "queued"
            ? tr("copycheck.queued")
            : pct === null
              ? tr("copycheck.running")
              : tr("copycheck.running_pct", { pct, done: formatBytes(c.bytesDone), total: formatBytes(c.bytesTotal) })}
        </span>
        <button
          type="button"
          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 hover:bg-[var(--color-surface-raised)]"
          onClick={() => void cancelCopyChecks(path)}
        >
          <X size={11} aria-hidden />
          {tr("cancel")}
        </button>
      </div>
    );
  }
  const how = tr(c.method === "package" ? "copycheck.how_package" : "copycheck.how_bytes");
  if (c.state === "ok")
    return (
      <div className={`${line} text-[var(--color-good)]`} data-testid="copy-check">
        {tr("copycheck.ok", { how })}
      </div>
    );
  if (c.state === "cancelled")
    return (
      <div className={`${line} text-[var(--color-muted)]`} data-testid="copy-check">
        {tr("copycheck.cancelled")}
      </div>
    );
  if (c.state === "failed")
    return (
      <div className={`${line} text-[var(--color-warn)]`} data-testid="copy-check">
        {tr("copycheck.failed", { why: engineWords(tr, undefined, c.error) })}
      </div>
    );
  const [verdict, advice] = copyVerdict(tr, c);
  // The game's data is right: a caution, not a broken file.
  const tone = c.damage?.kind === "metadata" ? "text-[var(--color-warn)]" : "text-[var(--color-bad)]";
  return (
    <div className={`${line} ${tone}`} data-testid="copy-check" data-verdict={c.damage?.kind}>
      <div className="font-medium">{verdict}</div>
      <div>{advice}</div>
      <details className="mt-0.5 text-[var(--color-muted)]">
        <summary className="cursor-pointer">{tr("copycheck.details")}</summary>
        <div className="mt-0.5">{tr("copycheck.details_how", { how })}</div>
        <ul className="mt-0.5 list-disc ps-4 font-mono">
          {c.problems.map((p) => (
            <li key={p} className="break-all">
              {p}
            </li>
          ))}
        </ul>
      </details>
    </div>
  );
}

/** What is wrong in plain words, and what to do about it. */
export function copyVerdict(tr: Translator, c: CopyCheck): [string, string] {
  const d = c.damage;
  const count = formatNumber(c.problems.length);
  switch (d?.kind) {
    case "data": {
      if (d.blocksTotal === 0) return [tr("copycheck.v_other", { count }), tr("copycheck.fix_again")];
      const pct = (d.blocksBad / d.blocksTotal) * 100;
      return [
        tr("copycheck.v_data", {
          bad: formatNumber(d.blocksBad),
          total: formatNumber(d.blocksTotal),
          pct: pct < 0.1 ? "<0.1" : pct.toFixed(1),
          size: formatBytes(d.blocksBad * BLOCK),
        }),
        tr("copycheck.fix_again"),
      ];
    }
    case "truncated":
      return [tr("copycheck.v_truncated", { have: formatBytes(d.bytesHave), need: formatBytes(d.bytesNeed) }), tr("copycheck.fix_truncated")];
    case "structure":
      return [tr("copycheck.v_structure", { count }), tr("copycheck.fix_again")];
    case "metadata":
      return [tr("copycheck.v_metadata", { count }), tr("copycheck.fix_metadata")];
    default:
      return [tr("copycheck.v_other", { count }), tr("copycheck.fix_other")];
  }
}
