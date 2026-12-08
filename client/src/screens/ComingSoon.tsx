import { Card, PageHeader } from "../components/Card";
import { useTr } from "../state/lang";

/** Upload, Files and Games: not built yet. */
export default function ComingSoon({ titleKey }: { titleKey: string }) {
  const tr = useTr();
  return (
    <div className="app-page">
      <PageHeader title={tr(titleKey)} />
      <Card>
        <p className="text-sm text-[var(--color-muted)]">{tr("coming_later")}</p>
      </Card>
    </div>
  );
}
