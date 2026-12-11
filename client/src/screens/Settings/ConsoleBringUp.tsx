/**
 * Bringing one PS4 up: what Settings › This PS4, Connection › Quick bring-up and Payloads ›
 * Playlists show over the same values (state/consoleSettings), so the three can never disagree.
 */
import { Select, Toggle } from "../../components";
import { useConsoleSettings, useConsoleSettingsStore } from "../../state/consoleSettings";
import { useTr } from "../../state/lang";
import { usePayloadPlaylists } from "../../state/payloadPlaylists";

export function AutoBringUpToggle({ addr, hint, className }: { addr: string; hint: string; className?: string }) {
  const tr = useTr();
  const on = useConsoleSettings(addr).autoBringUp;
  const set = useConsoleSettingsStore((s) => s.set);
  return (
    <Toggle
      className={className}
      checked={on}
      onChange={(autoBringUp) => set(addr, { autoBringUp })}
      label={tr("auto_bringup_label")}
      hint={hint}
      testId="auto-bring-up"
    />
  );
}

/** The bring-up playlist of one PS4. `compact`: Payloads' inline form. */
export function BringUpPlaylistSelect({ addr, compact = false }: { addr: string; compact?: boolean }) {
  const tr = useTr();
  const playlists = usePayloadPlaylists((s) => s.playlists);
  const id = useConsoleSettings(addr).bringUpPlaylist;
  const set = useConsoleSettingsStore((s) => s.set);
  const label = tr("bringup_playlist_label");
  return (
    <Select
      label={compact ? undefined : label}
      aria-label={compact ? label : undefined}
      hint={compact ? undefined : tr("bringup_playlist_hint")}
      value={playlists.some((p) => p.id === id) ? id : ""}
      onChange={(e) => set(addr, { bringUpPlaylist: e.target.value })}
      block={!compact}
      className={compact ? "min-w-[min(100%,10rem)] text-xs" : "text-xs"}
      data-testid="bringup-playlist-select"
      options={[{ value: "", label: tr("autoloader_bringup_none") }, ...playlists.map((p) => ({ value: p.id, label: p.name }))]}
    />
  );
}
