import { useCallback, useEffect, useState } from "react";
import { Radio, Square } from "lucide-react";
import { servedLinks, stopServedLinks, type ServedLink } from "../api/engine";
import { writeClipboard } from "../lib/clipboard";
import { formatBytes } from "../lib/format";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

/** "Serving n": the install links this computer is serving to a PS4's installer, with Stop.
 *  Hidden when there are none. */
export function ServingLinks() {
  const tr = useTr();
  const [links, setLinks] = useState<ServedLink[]>([]);
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setLinks(await servedLinks({ quiet: true }));
    } catch {
      // The button keeps what it last knew.
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);
  // Live counters while the list is open, or while anything is served.
  useEffect(() => {
    if (!open && links.length === 0) return;
    const id = setInterval(() => void load(), open ? 2000 : 10000);
    return () => clearInterval(id);
  }, [open, links.length, load]);

  const stop = async (ids: string[]) => {
    await stopServedLinks(ids).catch(() => undefined);
    await load();
  };
  const copy = async (key: string, text: string) => {
    if (await writeClipboard(text)) setCopied(key);
  };

  if (links.length === 0 && !open) return null;
  return (
    <>
      <Button size="sm" leftIcon={<Radio size={12} aria-hidden />} onClick={() => setOpen(true)} data-testid="serving-links">
        {tr("collection.serving", { n: links.length })}
      </Button>
      {open && (
        <Dialog
          title={tr("collection.serving_title")}
          onClose={() => setOpen(false)}
          footer={
            links.length > 1 ? (
              <div className="flex flex-wrap justify-end gap-2">
                <Button size="sm" onClick={() => void copy("all", links.map((l) => l.url).join("\n"))}>
                  {copied === "all" ? tr("logs_copied") : tr("collection.copy_all_links")}
                </Button>
                <Button size="sm" variant="danger" onClick={() => void stop(links.map((l) => l.id))}>
                  {tr("collection.stop_all")}
                </Button>
              </div>
            ) : undefined
          }
        >
          <p className="text-sm text-[var(--color-muted)]">{tr("collection.serving_body")}</p>
          {links.length === 0 && <p className="mt-3 text-sm">{tr("collection.serving_none")}</p>}
          <ul className="mt-3 flex flex-col gap-2">
            {links.map((l) => (
              <li
                key={l.id}
                className="rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface-2)] p-3 text-xs"
              >
                <div className="flex flex-wrap items-center gap-2">
                  <span className="min-w-0 break-all font-medium" dir="auto">
                    {l.name}
                  </span>
                  <span className="ms-auto tabular-nums text-[var(--color-muted)]">
                    {l.requests > 0
                      ? tr("collection.serving_sent", {
                          sent: formatBytes(Math.min(l.sent, l.size)),
                          total: formatBytes(l.size),
                        })
                      : tr("collection.serving_waiting")}
                  </span>
                </div>
                {l.url && (
                  <div className="mt-1 break-all font-mono text-[0.6875rem] text-[var(--color-muted)]" dir="ltr">
                    {l.url}
                  </div>
                )}
                <div className="mt-2 flex flex-wrap gap-1.5">
                  {l.url && (
                    <Button size="sm" onClick={() => void copy(l.id, l.url)}>
                      {copied === l.id ? tr("logs_copied") : tr("collection.copy_url")}
                    </Button>
                  )}
                  <Button size="sm" leftIcon={<Square size={11} aria-hidden />} onClick={() => void stop([l.id])}>
                    {tr("collection.stop")}
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        </Dialog>
      )}
    </>
  );
}
