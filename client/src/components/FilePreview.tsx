import { useEffect, useState } from "react";
import { downloadUrl, EngineError } from "../api/engine";
import { localBaseName } from "../lib/ps4Path";
import type { Preview } from "../lib/filePreview";
import { useTr } from "../state/lang";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";
import { Spinner } from "./Spinner";

type Shown = { picture: string } | { text: string };

/** A picture or a text file on the PS4, read to look at: nothing is saved on this computer. */
export function FilePreview({ addr, path, preview, onClose }: { addr: string; path: string; preview: Preview; onClose: () => void }) {
  const tr = useTr();
  const [shown, setShown] = useState<Shown | null>(null);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    const abort = new AbortController();
    let url = "";
    const read = async () => {
      const res = await fetch(downloadUrl(addr, path), { signal: abort.signal });
      if (!res.ok) throw new EngineError("http", `HTTP ${res.status}`, res.status);
      if (preview.kind === "text") return { text: await res.text() };
      url = URL.createObjectURL(new Blob([await res.arrayBuffer()], { type: preview.type }));
      return { picture: url };
    };
    read().then(
      (s) => {
        if (!abort.signal.aborted) setShown(s);
        else if (url) URL.revokeObjectURL(url);
      },
      (e: unknown) => {
        if (!abort.signal.aborted) setError(e);
      },
    );
    return () => {
      abort.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [addr, path, preview]);
  return (
    <Dialog title={localBaseName(path)} onClose={onClose}>
      {error !== null ? (
        <ErrorCard error={error} />
      ) : !shown ? (
        <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Spinner size={14} />
          {tr("loading")}
        </p>
      ) : "picture" in shown ? (
        <img
          src={shown.picture}
          alt={localBaseName(path)}
          className="mx-auto max-h-[70vh] max-w-full object-contain"
          onError={() => setError(new Error(tr("files_preview_broken")))}
        />
      ) : (
        <pre className="max-h-[70vh] overflow-auto whitespace-pre-wrap break-words rounded-[var(--radius-field)] bg-[var(--color-surface-2)] p-3 font-mono text-xs" dir="ltr">
          {shown.text}
        </pre>
      )}
    </Dialog>
  );
}
