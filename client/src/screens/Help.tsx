/**
 * Help (/faq): the FAQ, About and the release notes as three tabs (`?tab=faq|about|whats-new`).
 * Each tab is the old screen's body; this header replaces theirs. The FAQ's own links (`?item=`,
 * `?q=`, `?topic=`) open the FAQ tab, and the old addresses (/about, /changelog, /whats-new)
 * open theirs.
 */
import { CircleHelp, Info, Sparkles } from "lucide-react";
import { useSearchParams } from "react-router";
import { EmbeddedScreen, PageHeader } from "../components/Card";
import { Tabs, tabId } from "../components/Tabs";
import { useTr } from "../state/lang";
import About from "./About";
import Changelog from "./Changelog";
import FAQ from "./FAQ";

export type HelpTab = "faq" | "about" | "whats-new";

/** The tab `?tab=` asks for; the FAQ for anything else. */
export function helpTab(tab: string | null): HelpTab {
  return tab === "about" || tab === "whats-new" ? tab : "faq";
}

const INTRO: Record<HelpTab, string> = {
  faq: "faq_intro",
  about: "about_intro",
  "whats-new": "changelog_intro",
};

export default function Help() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const tab = helpTab(params.get("tab"));
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_help")} icon={CircleHelp} description={tr(INTRO[tab])} />
      <Tabs
        tabs={[
          { id: "faq", label: tr("nav_faq"), icon: CircleHelp },
          { id: "about", label: tr("about"), icon: Info },
          { id: "whats-new", label: tr("whats_new"), icon: Sparkles },
        ]}
        value={tab}
        // Another tab drops the FAQ's own links (an answer, a search), so coming back is the list.
        onChange={(id) => setParams(id === "faq" ? {} : { tab: id })}
        ariaLabel={tr("nav_help")}
        idPrefix="help"
        panelId="help-panel"
      />
      <div id="help-panel" role="tabpanel" aria-labelledby={tabId("help", tab)} className="flex flex-col gap-4">
        <EmbeddedScreen.Provider value={true}>
          {tab === "about" ? <About /> : tab === "whats-new" ? <Changelog /> : <FAQ />}
        </EmbeddedScreen.Provider>
      </div>
    </div>
  );
}
