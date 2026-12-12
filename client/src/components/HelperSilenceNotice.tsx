import { AlertTriangle, Bug, X } from "lucide-react";
import { Link } from "react-router";

import { dismissSilenceNotice, silenceNoticeFor, useHelperSilenceStore, type SilenceView } from "../state/helperSilence";
import { useTr } from "../state/lang";

/** What to do after the PS4 stopped answering right after a helper send. */
export function HelperSilenceNoticeView({ view, onDismiss }: { view: SilenceView | null; onDismiss: () => void }) {
  const tr = useTr();
  if (!view) return null;
  return (
    <div
      role="alert"
      data-testid="helper-silence-notice"
      className="rounded-[var(--radius-card)] border border-[color-mix(in_srgb,var(--color-warn)_35%,transparent)] bg-[var(--color-warn-soft)] p-3 text-[var(--color-text)]"
    >
      <div className="flex items-start gap-2.5">
        <AlertTriangle size={16} aria-hidden className="mt-0.5 shrink-0 text-[var(--color-warn)]" />
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium">{tr("helper_silence_title")}</p>
          <p className="mt-0.5 text-xs leading-relaxed text-[var(--color-muted)]">{tr("helper_silence_body")}</p>
          {view.held ? (
            <p className="mt-1 text-xs leading-relaxed text-[var(--color-muted)]" data-testid="helper-silence-held">
              {tr("helper_silence_held")}
            </p>
          ) : null}
          <Link
            to="/bug-report"
            className="mt-2 inline-flex items-center gap-1.5 text-xs font-medium text-[var(--color-accent-bright)] hover:underline"
            data-testid="helper-silence-report"
          >
            <Bug size={13} aria-hidden />
            {tr("helper_silence_report")}
          </Link>
        </div>
        <button
          type="button"
          onClick={onDismiss}
          className="-me-1 -mt-1 shrink-0 rounded-full p-1.5 text-[var(--color-muted)] hover:bg-[var(--color-surface-2)] hover:text-[var(--color-text)] max-md:p-2.5"
          aria-label={tr("dismiss")}
          title={tr("dismiss")}
          data-testid="helper-silence-dismiss"
        >
          <X size={14} aria-hidden />
        </button>
      </div>
    </div>
  );
}

/** The notice for `addr`, while there is one. */
export function HelperSilenceNotice({ addr }: { addr: string }) {
  const view = useHelperSilenceStore((s) => silenceNoticeFor(s, addr));
  return <HelperSilenceNoticeView view={view} onDismiss={() => dismissSilenceNotice(addr)} />;
}
