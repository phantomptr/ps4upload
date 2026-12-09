import { useMemo, useState } from "react";
import { ChevronDown, Search } from "lucide-react";
import { useSearchParams } from "react-router";
import { Card, PageHeader } from "../components/Card";
import { FAQ_ENTRIES, faqAnswerKey, faqBlocks, faqQuestionKey, searchFaq, type FaqEntry } from "../lib/faq";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] ps-9 pe-3 text-sm placeholder:text-[var(--color-muted)]";

/** The app's FAQ (the same questions as FAQ.md), translated, each answer opened on request. */
export default function FAQ() {
  const tr = useTr();
  // `/faq?q=…` opens with that search (an install error links its answer this way).
  const [params] = useSearchParams();
  const [query, setQuery] = useState(() => params.get("q") ?? "");
  const shown = useMemo(() => searchFaq(FAQ_ENTRIES, (k) => tr(k), query), [tr, query]);
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_faq")} description={tr("faq_intro")} />
      <label className="relative block max-w-md">
        <span className="sr-only">{tr("faq_search")}</span>
        <Search
          className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
          aria-hidden
        />
        <input
          type="search"
          className={fieldClass}
          placeholder={tr("faq_search")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </label>
      <Card>
        {shown.length === 0 ? (
          <p className="text-sm text-[var(--color-muted)]">{tr("faq_no_match")}</p>
        ) : (
          <ul className="flex flex-col divide-y divide-[var(--color-border)]">
            {shown.map((e) => (
              <Question key={e.id} entry={e} open={query.trim() !== ""} />
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}

function Question({ entry, open }: { entry: FaqEntry; open: boolean }) {
  const tr = useTr();
  const blocks = faqBlocks(tr(faqAnswerKey(entry.id)));
  return (
    <li>
      {/* A search opens every match; `key` resets the toggle when it does. */}
      <details key={String(open)} open={open} className="group py-1">
        <summary className="flex cursor-pointer list-none items-center justify-between gap-3 py-2 text-sm font-medium">
          <span>{tr(faqQuestionKey(entry.id))}</span>
          <ChevronDown className="h-4 w-4 shrink-0 transition-transform group-open:rotate-180" aria-hidden />
        </summary>
        <div className="flex flex-col gap-2 pb-3 text-sm text-[var(--color-muted)]">
          {blocks.map((b, i) =>
            b.kind === "para" ? (
              <p key={i}>{b.text}</p>
            ) : (
              <ul key={i} className="flex list-disc flex-col gap-1 ps-5">
                {b.items.map((item, j) => (
                  <li key={j}>{item}</li>
                ))}
              </ul>
            ),
          )}
          {entry.code && (
            <pre
              dir="ltr"
              className="overflow-x-auto rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2 font-mono text-xs text-[var(--color-text)]"
            >
              {entry.code}
            </pre>
          )}
        </div>
      </details>
    </li>
  );
}
