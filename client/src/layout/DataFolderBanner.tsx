import { useEffect, useState } from "react";
import { Callout } from "../components/Callout";
import { dataFolderText, fetchDataFolderProblem, type DataFolderProblem } from "../lib/dataFolder";
import { useDocumentVisible } from "../lib/visibility";
import { useTr } from "../state/lang";

/** Asked again this often while something is wrong, so the banner goes once it is repaired. */
const REFRESH_MS = 30_000;

export function DataFolderBannerView({ problem }: { problem: DataFolderProblem | null }) {
  const tr = useTr();
  if (!problem) return null;
  const { title, body, todo } = dataFolderText(problem, tr);
  return (
    <Callout tone="error" className="mx-3 mt-3 md:mx-6" title={title}>
      {[body, todo].filter(Boolean).join(" ")}
      {problem.command && !problem.restart && (
        <code className="mt-1 block select-all break-all font-mono text-xs" dir="ltr" data-testid="data-folder-command">
          {problem.command}
        </code>
      )}
    </Callout>
  );
}

/** Shown on every screen while the engine can't keep anything (engine data_folder.rs): in Docker the
 *  folder mounted for it can belong to another user, and then no PS4 can be reached. */
export function DataFolderBanner() {
  const visible = useDocumentVisible();
  const [problem, setProblem] = useState<DataFolderProblem | null>(null);
  const wrong = problem !== null;

  useEffect(() => {
    if (!visible) return;
    let gone = false;
    const read = () =>
      void fetchDataFolderProblem()
        .then((p) => !gone && setProblem(p))
        // The engine is down or busy: what was shown stays.
        .catch(() => undefined);
    read();
    const id = wrong ? setInterval(read, REFRESH_MS) : undefined;
    return () => {
      gone = true;
      clearInterval(id);
    };
  }, [visible, wrong]);

  return <DataFolderBannerView problem={problem} />;
}
