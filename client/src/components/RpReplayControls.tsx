// Instant replay in the stream's controls: how many seconds the engine keeps (off, 15, 30, 60)
// and Save replay, which turns them into an MP4 on this computer. Not tried on a PS4 yet.

import { Clapperboard } from "lucide-react";
import { useState } from "react";
import { Button } from "./Button";
import { saveBinaryFile } from "../lib/desktop";
import { errorText } from "../lib/errorText";
import { REPLAY_WINDOWS, fetchReplayMp4, loadReplayWindow, saveReplayWindow, type ReplayWindow } from "../lib/rpReplay";
import { useTr } from "../state/lang";

export function RpReplayControls({
  addr,
  setReplay,
  onNote,
}: {
  addr: string;
  /** Tells the running session (the stream's WebSocket). */
  setReplay: (seconds: number) => void;
  onNote: (text: string) => void;
}) {
  const tr = useTr();
  const [secs, setSecs] = useState<ReplayWindow>(loadReplayWindow);
  const [saving, setSaving] = useState(false);
  const change = (s: ReplayWindow) => {
    setSecs(s);
    saveReplayWindow(s);
    setReplay(s);
  };
  const save = async () => {
    setSaving(true);
    onNote("");
    try {
      const mp4 = await fetchReplayMp4(addr);
      const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
      const where = await saveBinaryFile(`ps4-replay-${stamp}.mp4`, tr("rp_replay_save_title"), mp4);
      if (where !== null) onNote(tr("rp_replay_saved"));
    } catch (e) {
      onNote(tr("rp_replay_failed", { error: errorText(tr, e) }));
    } finally {
      setSaving(false);
    }
  };
  return (
    <span className="inline-flex items-center gap-2" data-testid="rp-replay">
      <label className="inline-flex items-center gap-1 text-xs">
        {tr("rp_replay")}
        <select
          className="min-h-8 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-xs"
          value={secs}
          onChange={(e) => change(Number(e.target.value) as ReplayWindow)}
          data-testid="rp-replay-window"
        >
          {REPLAY_WINDOWS.map((s) => (
            <option key={s} value={s}>
              {s === 0 ? tr("rp_replay_off") : tr("rp_replay_seconds", { n: s })}
            </option>
          ))}
        </select>
      </label>
      {secs > 0 && (
        <Button onClick={() => void save()} loading={saving} data-testid="rp-replay-save">
          <Clapperboard className="h-4 w-4" aria-hidden />
          {tr("rp_replay_save")}
        </Button>
      )}
    </span>
  );
}
