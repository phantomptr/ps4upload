import { useState } from "react";
import { RotateCcw } from "lucide-react";
import { ENGINE_URL, LOCAL_ENGINE_URL } from "../../api/engine";
import { engineUrlIsValid, normalizeEngineUrl, saveEngineUrl, savedEngineUrl } from "../../lib/engineUrl";
import { logAction } from "../../lib/appLog";
import { useTr } from "../../state/lang";
import { isLoopbackUrl } from "../../state/engine";
import { Button } from "../Button";
import { useConfirm } from "../ConfirmDialog";
import { Input } from "../Input";

/** Settings › App › Engine (the desktop app): where the app finds its engine, and a restart of
 *  this computer's own. A changed address takes effect by reloading the app. */
export function EngineSettings({ reload = () => window.location.reload() }: { reload?: () => void }) {
  const tr = useTr();
  const saved = savedEngineUrl();
  const [draft, setDraft] = useState(saved);
  const [invalid, setInvalid] = useState(false);
  const commit = (raw: string) => {
    if (!engineUrlIsValid(raw)) {
      setInvalid(true);
      return;
    }
    const next = normalizeEngineUrl(raw);
    setDraft(next);
    if (next === saved) return;
    logAction(next ? "engine: use an engine elsewhere" : "engine: use this computer's own");
    saveEngineUrl(next);
    reload();
  };
  return (
    <div className="flex flex-col gap-3">
      <Input
        label={tr("engine_url_label")}
        type="text"
        value={draft}
        placeholder={LOCAL_ENGINE_URL}
        spellCheck={false}
        dir="ltr"
        onChange={(e) => {
          setDraft(e.target.value);
          setInvalid(false);
        }}
        onBlur={() => commit(draft)}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit(draft);
        }}
        error={invalid ? tr("engine_url_invalid") : undefined}
        hint={tr("engine_url_hint")}
        data-testid="engine-url"
        rightSlot={
          saved ? (
            <button
              type="button"
              onClick={() => {
                setDraft("");
                setInvalid(false);
                commit("");
              }}
              className="text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]"
            >
              {tr("engine_url_reset")}
            </button>
          ) : null
        }
      />
      {isLoopbackUrl(ENGINE_URL) && <RestartEngineRow />}
    </div>
  );
}

/** Stop and start this computer's engine without restarting the app: picks up a rebuilt engine,
 *  or clears one that misbehaves. Asks first, since transfers it runs stop. */
function RestartEngineRow() {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const restart = async () => {
    const ok = await confirm({
      title: tr("engine_restart_title"),
      body: tr("engine_restart_body"),
      confirmLabel: tr("engine_restart"),
    });
    if (!ok) return;
    setBusy(true);
    setNote(null);
    logAction("engine: restart from Settings");
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("engine_restart");
      setNote({ ok: true, text: tr("engine_restart_done") });
    } catch (e) {
      setNote({ ok: false, text: tr("engine_restart_failed", { error: e instanceof Error ? e.message : String(e) }) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-wrap items-center gap-3">
      {dialog}
      <Button size="sm" variant="secondary" loading={busy} leftIcon={<RotateCcw className="h-3.5 w-3.5" aria-hidden />} onClick={() => void restart()} data-testid="engine-restart">
        {tr("engine_restart")}
      </Button>
      {note && <span className={`text-xs ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>{note.text}</span>}
    </div>
  );
}
