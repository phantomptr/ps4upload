import { useMemo } from "react";
import changelog from "virtual:changelog";
import { Card, PageHeader } from "../components/Card";
import { ChangelogView } from "../components/ChangelogView";
import { HelpTabs } from "../components/HelpTabs";
import { AppUpdatesCard } from "../components/settings/AppUpdatesCard";
import { parseChangelog } from "../lib/changelog";
import { useTr } from "../state/lang";

export default function Changelog() {
  const tr = useTr();
  const blocks = useMemo(() => parseChangelog(changelog), []);

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("whats_new")} description={tr("changelog_intro")} />
      <HelpTabs />

      <AppUpdatesCard />

      <Card>
        <ChangelogView blocks={blocks} />
      </Card>
    </div>
  );
}
