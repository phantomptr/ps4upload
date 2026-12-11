import { useEffect, useMemo, useState } from "react";
import { useSearchParams } from "react-router";
import { Check, ChevronDown, Link2, Search, X } from "lucide-react";
import { Button, EmptyState, PageHeader } from "../components";
import { Tabs, tabId } from "../components/Tabs";
import {
  FAQ_ENTRIES,
  FAQ_TOPICS,
  faqAnswerKey,
  faqBlocks,
  faqLink,
  faqQuestionKey,
  faqTopicFor,
  searchFaq,
  type FaqEntry,
} from "../lib/faq";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-11 w-full rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] ps-10 pe-11 [&::-webkit-search-cancel-button]:appearance-none text-sm placeholder:text-[var(--color-muted)]";

/**
 * Help: the app's FAQ (the same questions as FAQ.md), translated, in topics. `/faq?item=<id>`
 * opens one answer (a screen's Help link), `/faq?q=<words>` searches, `/faq?topic=<id>` opens a
 * topic. A search looks in every topic.
 */
export default function FAQ() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const item = params.get("item");
  const [query, setQuery] = useState(() => params.get("q") ?? "");
  // The screen stays alive while another is on show (layout/KeptScreens): a link to an answer
  // that arrives later shows that answer, not what an old search left filtered.
  const [linkedItem, setLinkedItem] = useState(item);
  if (item !== linkedItem) {
    setLinkedItem(item);
    if (item) setQuery(params.get("q") ?? "");
  }
  const topic = faqTopicFor(item, params.get("topic"));
  const searching = query.trim() !== "";
  const words = useMemo(() => query.toLowerCase().split(/\s+/).filter(Boolean), [query]);
  // Open all / Close all, for the topic on show.
  const [all, setAll] = useState<{ topic: string; open: boolean } | null>(null);
  const shown = useMemo(
    () => (searching ? searchFaq(FAQ_ENTRIES, (k) => tr(k), query) : FAQ_ENTRIES.filter((e) => e.topic === topic)),
    [tr, query, searching, topic],
  );

  // The asked-for answer scrolls into view once it is on screen.
  useEffect(() => {
    if (!item) return;
    document.getElementById(`faq-${item}`)?.scrollIntoView({ block: "center" });
  }, [item]);

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_help")} description={tr("faq_intro")} />
      <div className="flex flex-wrap items-center gap-3">
      <label className="relative block w-full max-w-md">
        <span className="sr-only">{tr("faq_search")}</span>
        <Search
          className="pointer-events-none absolute start-4 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
          aria-hidden
        />
        <input
          type="search"
          className={fieldClass}
          placeholder={tr("faq_search")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        {query && (
          <button
            type="button"
            onClick={() => setQuery("")}
            aria-label={tr("faq_clear_search")}
            className="absolute end-1 top-1/2 grid h-9 w-9 -translate-y-1/2 place-items-center rounded-full text-[var(--color-muted)] hover:text-[var(--color-text)]"
          >
            <X size={14} aria-hidden />
          </button>
        )}
      </label>
      {searching ? (
        <span className="text-xs text-[var(--color-muted)]" data-testid="faq-hit-count" role="status">
          {tr("faq_results", { count: shown.length })}
        </span>
      ) : (
        <Button size="sm" variant="ghost" onClick={() => setAll({ topic, open: !(all?.topic === topic && all.open) })}>
          {all?.topic === topic && all.open ? tr("faq_collapse_all") : tr("faq_expand_all")}
        </Button>
      )}
      </div>
      {!searching && (
        <Tabs
          tabs={FAQ_TOPICS.map((id) => ({
            id,
            label: tr(`faq_topic_${id}`),
            badge: FAQ_ENTRIES.filter((e) => e.topic === id).length,
          }))}
          value={topic}
          onChange={(id) => setParams({ topic: id }, { replace: true })}
          ariaLabel={tr("faq_topics_label")}
          idPrefix="faq"
          panelId="faq-panel"
        />
      )}
      <div
        id="faq-panel"
        role={searching ? undefined : "tabpanel"}
        aria-labelledby={searching ? undefined : tabId("faq", topic)}
      >
        {shown.length === 0 ? (
          <EmptyState icon={Search} title={tr("faq_no_match")} />
        ) : (
          <ul className="flex flex-col gap-2">
            {shown.map((e) => (
              <Question key={e.id} entry={e} words={words} open={searching || e.id === item || (all?.topic === e.topic && all.open)} />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

/** Each search word found in `text`, marked. */
function Marked({ text, words }: { text: string; words: readonly string[] }) {
  if (words.length === 0) return <>{text}</>;
  const escaped = words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return (
    <>
      {text.split(new RegExp(`(${escaped.join("|")})`, "gi")).map((p, i) =>
        words.includes(p.toLowerCase()) ? (
          <mark key={i} className="rounded bg-[var(--color-accent-soft)] px-0.5 text-[var(--color-text)]">
            {p}
          </mark>
        ) : (
          <span key={i}>{p}</span>
        ),
      )}
    </>
  );
}

function Question({ entry, open, words }: { entry: FaqEntry; open: boolean; words: readonly string[] }) {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  const blocks = faqBlocks(tr(faqAnswerKey(entry.id)));
  const copy = async () => {
    const url = `${window.location.origin}${window.location.pathname}#${faqLink(entry.id)}`;
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // No clipboard here (an older browser): nothing to do.
    }
  };
  return (
    <li id={`faq-${entry.id}`} data-faq-item={entry.id}>
      {/* A search opens every match; `key` resets the toggle when it does. */}
      <details key={String(open)} open={open} className="group rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-4 py-1 shadow-[var(--edge-highlight),var(--shadow-1)]">
        <summary className="flex cursor-pointer list-none items-center justify-between gap-3 py-2 text-sm font-medium">
          <span>
            <Marked text={tr(faqQuestionKey(entry.id))} words={words} />
          </span>
          <ChevronDown className="h-4 w-4 shrink-0 transition-transform group-open:rotate-180" aria-hidden />
        </summary>
        <div className="flex flex-col gap-2 pb-3 text-sm text-[var(--color-muted)]">
          {blocks.map((b, i) =>
            b.kind === "para" ? (
              <p key={i}>
                <Marked text={b.text} words={words} />
              </p>
            ) : (
              <ul key={i} className="flex list-disc flex-col gap-1 ps-5">
                {b.items.map((it, j) => (
                  <li key={j}>
                    <Marked text={it} words={words} />
                  </li>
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
          <div>
            <button
              type="button"
              onClick={() => void copy()}
              className="inline-flex items-center gap-1.5 rounded-full px-2 py-1 text-xs font-medium text-[var(--color-accent-bright)] hover:bg-[var(--color-surface-2)]"
            >
              {copied ? <Check className="h-3.5 w-3.5" aria-hidden /> : <Link2 className="h-3.5 w-3.5" aria-hidden />}
              <span aria-live="polite">{copied ? tr("faq_link_copied") : tr("faq_copy_link")}</span>
            </button>
          </div>
        </div>
      </details>
    </li>
  );
}
