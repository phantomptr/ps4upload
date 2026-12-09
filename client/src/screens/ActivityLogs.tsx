/**
 * Activity & Logs, one screen like the sibling app's: Tasks (Now: the uploads and what runs;
 * History: every job and its result) and Logs (the engine's, the helper's, the PS4's). Each part
 * is the screen it used to be, shown as a tab; the old addresses (/transfers, /logs) open their
 * tab. A bug report is one click away in the header.
 */
import { Activity as ActivityIcon, BarChart3, Bug, History, ListTodo, Radio, ScrollText } from "lucide-react";
import { Link, useLocation, useSearchParams } from "react-router";
import { EmbeddedScreen, PageHeader } from "../components/Card";
import { Tabs, tabId } from "../components/Tabs";
import { ActivityStats } from "../components/ActivityStats";
import { useTr } from "../state/lang";
import Activity from "./Activity";
import Logs from "./Logs";
import Transfers from "./Transfers";

type Top = "tasks" | "logs";
type View = "now" | "history" | "stats";

/** The tab an address and its `?tab=` / `?view=` ask for: /logs is Logs, /transfers is Tasks › Now,
 *  /activity is Tasks › History unless the query says otherwise. */
export function activityTabs(pathname: string, tab: string | null, view: string | null): { top: Top; view: View } {
  const top: Top = tab === "logs" || tab === "tasks" ? tab : pathname.startsWith("/logs") ? "logs" : "tasks";
  const v: View = view === "now" || view === "history" || view === "stats" ? view : pathname.startsWith("/transfers") ? "now" : "history";
  return { top, view: v };
}

export default function ActivityLogs() {
  const tr = useTr();
  const { pathname } = useLocation();
  const [params, setParams] = useSearchParams();
  const { top, view } = activityTabs(pathname, params.get("tab"), params.get("view"));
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
        description={tr(top === "logs" ? "logs_intro" : view === "now" ? "transfers_intro" : "activity_intro")}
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
          { id: "tasks", label: tr("activity_tab_tasks"), icon: ListTodo },
          { id: "logs", label: tr("nav_logs"), icon: ScrollText },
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
                { id: "now", label: tr("activity_view_now"), icon: Radio },
                { id: "history", label: tr("activity_view_history"), icon: History },
                { id: "stats", label: tr("activity_view_stats"), icon: BarChart3 },
              ]}
              value={view}
              onChange={(id) => set({ tab: "tasks", view: id })}
              ariaLabel={tr("activity_tab_tasks")}
              idPrefix="activity-view"
              panelId="activity-view-panel"
            />
            <div id="activity-view-panel" role="tabpanel" aria-labelledby={tabId("activity-view", view)}>
              <EmbeddedScreen.Provider value={true}>
                {view === "now" ? <Transfers /> : view === "stats" ? <ActivityStats /> : <Activity />}
              </EmbeddedScreen.Provider>
            </div>
          </>
        )}
        {top === "logs" && (
          <EmbeddedScreen.Provider value={true}>
            <Logs />
          </EmbeddedScreen.Provider>
        )}
      </div>
    </div>
  );
}
