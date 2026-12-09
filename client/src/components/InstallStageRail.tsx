import { Fragment } from "react";
import { Check, ChevronRight, X } from "lucide-react";
import type { InstallStage, InstallStageKey } from "../lib/installStages";
import { useTr } from "../state/lang";
import { Spinner } from "./Spinner";

const LABEL: Record<InstallStageKey, string> = {
  uninstall: "install_stage_uninstall",
  send: "install_stage_send",
  install: "install_stage_install",
  done: "install_stage_done",
};

/** An install row's steps on one line: "Sending ✓ › Installing 62% › Done". */
export function InstallStageRail({ stages, pct }: { stages: InstallStage[]; pct?: number | null }) {
  const tr = useTr();
  if (stages.length < 2) return null;
  return (
    <ol
      className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs text-[var(--color-muted)]"
      aria-label={tr("install_stages")}
      data-testid="install-stages"
    >
      {stages.map((s, i) => (
        <Fragment key={s.key}>
          {i > 0 && <ChevronRight size={12} aria-hidden className="shrink-0 rtl:rotate-180" />}
          <li
            data-state={s.state}
            aria-current={s.state === "active" ? "step" : undefined}
            className={
              s.state === "active"
                ? "inline-flex items-center gap-1 font-medium text-[var(--color-text)]"
                : s.state === "done"
                  ? "inline-flex items-center gap-1 text-[var(--color-good)]"
                  : s.state === "failed"
                    ? "inline-flex items-center gap-1 text-[var(--color-bad)]"
                    : "inline-flex items-center gap-1"
            }
          >
            {s.state === "done" && <Check size={12} aria-hidden />}
            {s.state === "active" && s.key !== "done" && <Spinner size={12} tone="inherit" />}
            {s.state === "failed" && <X size={12} aria-hidden />}
            {tr(LABEL[s.key])}
            {s.key === "send" && s.state === "active" && pct != null && pct > 0 && ` ${Math.round(pct)}%`}
          </li>
        </Fragment>
      ))}
    </ol>
  );
}
