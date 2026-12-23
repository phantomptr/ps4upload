/**
 * Activity & Logs, one screen like the sibling app's: Tasks (Now: the uploads and what runs;
 * History: every job and its result), Logs (the engine's, the helper's, the PS4's) and the Audit
 * log. The old addresses (/activity, /transfers, /logs) open their tab. A bug report is one click away in the header.
 */
import { Activity as ActivityIcon, Bug, ScrollText, ShieldCheck } from "lucide-react";
import { Link, useSearchParams } from "react-router";
import { EmbeddedScreen, PageHeader } from "../components/Card";
import { Tabs, tabId } from "../components/Tabs";
import { AuditLog } from "../components/AuditLog";
import { ActivityStats } from "../components/ActivityStats";
import { PlayTimeCard } from "../components/PlayTimeCard";
import { useTr } from "../state/lang";
import Activity from "./Activity";
import Logs from "./Logs";
import Transfers from "./Transfers";

type Top = "tasks" | "logs" | "audit";
type View = "now" | "history" | "stats";

/** The tab `?tab=` and `?view=` ask for: Tasks › Now unless they say another. */
export function activityTabs(tab: string | null, view: string | null): { top: Top; view: View } {
  return {
    top: tab === "logs" || tab === "audit" ? tab : "tasks",
    view: view === "history" || view === "stats" ? view : "now",
  };
}

const INTRO: Record<Top, string> = { tasks: "activity_intro", logs: "logs_intro", audit: "audit_intro" };

export default function ActivityLogs() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const { top, view } = activityTabs(params.get("tab"), params.get("view"));
  const set = (patch: Record<string, string>) =>
    setParams((p) => {
      const q = new URLSearchParams(p);
      for (const [k, v] of Object.entries(patch)) q.set(k, v);
      return q;
    });

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader
        title={tr("activity_logs_title")}
        icon={ActivityIcon}
        description={tr(top === "tasks" && view === "now" ? "transfers_intro" : INTRO[top])}
        help="logs"
        right={
          <Link to="/bug-report" className="chip min-h-9 gap-2 px-4 text-sm">
            <Bug size={14} aria-hidden />
            {tr("nav_bug_report")}
          </Link>
        }
      />
      <Tabs
        tabs={[
          { id: "tasks", label: tr("activity_tab_tasks"), icon: ActivityIcon },
          { id: "logs", label: tr("nav_logs"), icon: ScrollText },
          { id: "audit", label: tr("logs_tab_audit"), icon: ShieldCheck },
        ]}
        value={top}
        onChange={(id) => set({ tab: id })}
        ariaLabel={tr("activity_logs_title")}
        idPrefix="activity-top"
        panelId="activity-top-panel"
      />
      <div id="activity-top-panel" role="tabpanel" aria-labelledby={tabId("activity-top", top)} className="flex flex-col gap-4">
        {top === "tasks" && (
          <>
            <Tabs
              size="sm"
              tabs={[
                { id: "now", label: tr("activity_view_now") },
                { id: "history", label: tr("activity_view_history") },
                { id: "stats", label: tr("activity_view_stats") },
              ]}
              value={view}
              onChange={(id) => set({ tab: "tasks", view: id })}
              ariaLabel={tr("activity_tab_tasks")}
              idPrefix="activity-view"
              panelId="activity-view-panel"
            />
            <div id="activity-view-panel" role="tabpanel" aria-labelledby={tabId("activity-view", view)}>
              <EmbeddedScreen.Provider value={true}>
                {view === "now" ? (
                  <Transfers />
                ) : view === "stats" ? (
                  <div className="flex flex-col gap-4">
                    <PlayTimeCard />
                    <ActivityStats />
                  </div>
                ) : (
                  <Activity />
                )}
              </EmbeddedScreen.Provider>
            </div>
          </>
        )}
        {top === "audit" && <AuditLog />}
        {top === "logs" && (
          <EmbeddedScreen.Provider value={true}>
            <Logs />
          </EmbeddedScreen.Provider>
        )}
      </div>
    </div>
  );
}
