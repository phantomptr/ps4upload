// "Folder layout: By game / By user" for the automatic backups' folder, with the game's name in
// its folder by user. PS4 saves stay encrypted: a backup goes back only to the same PS4 and user,
// so there is no decrypted copy to offer.

import { useId } from "react";

import type { BackupLayout } from "../../api/engine";
import { useTr } from "../../state/lang";

/** The layout settings this card changes. */
export interface LayoutSettings {
  layout?: BackupLayout;
  gameNames?: boolean;
}

/** Whether the engine can arrange backups by user: an older one leaves `layout` out. */
export function layoutSupported(settings: LayoutSettings | null | undefined): boolean {
  return typeof settings?.layout === "string";
}

/** Where a backup goes in the folder, as an example path. */
export function layoutExample(layout: BackupLayout, gameNames: boolean): string {
  if (layout === "by_game") return "CUSA01234/20261117-101500-auto/10000001/sdimg_SAVEDATA00";
  const game = gameNames ? "CUSA01234 - Game Name" : "CUSA01234";
  return `Alex_10000001/${game}/20261117-101500-10000001-auto/10000001/sdimg_SAVEDATA00`;
}

export function BackupLayoutChoice({
  settings,
  onChange,
  disabled,
}: {
  settings: LayoutSettings;
  onChange: (patch: LayoutSettings) => void;
  disabled?: boolean;
}) {
  const tr = useTr();
  const id = useId();
  const layout = settings.layout ?? "by_game";
  const byUser = layout === "by_user";
  const gameNames = !!settings.gameNames;
  return (
    <div className="flex flex-col gap-1 border-t border-[var(--color-border)] pt-3" data-testid="auto-backup-layout">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <label htmlFor={id} className="text-[var(--color-muted)]">
          {tr("saves_layout_label", undefined, "Folder layout")}
        </label>
        <select
          id={id}
          className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
          value={layout}
          disabled={disabled}
          onChange={(e) => onChange({ layout: e.target.value as BackupLayout })}
          data-testid="auto-backup-layout-select"
        >
          <option value="by_game">{tr("saves_layout_by_game", undefined, "By game")}</option>
          <option value="by_user">{tr("saves_layout_by_user", undefined, "By user")}</option>
        </select>
      </div>
      <p className="break-all font-mono text-[11px] text-[var(--color-muted)]" dir="ltr" data-testid="auto-backup-layout-example">
        {layoutExample(layout, gameNames)}
      </p>
      <p className="text-xs text-[var(--color-muted)]">
        {byUser
          ? tr(
              "saves_layout_by_user_note_ps4",
              undefined,
              "Each user gets a folder named after them and their user number, with a folder for each game. Backups made before stay where they are and still show.",
            )
          : tr("saves_layout_by_game_note", undefined, "One folder per game, every user's backups in it.")}
      </p>
      {byUser && (
        <label className="mt-1 flex items-center gap-2">
          <input
            type="checkbox"
            checked={gameNames}
            disabled={disabled}
            onChange={(e) => onChange({ gameNames: e.target.checked })}
            data-testid="auto-backup-layout-game-names"
          />
          {tr("saves_layout_game_names", undefined, "Add the game's name to its folder")}
        </label>
      )}
    </div>
  );
}
