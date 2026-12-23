import { useState } from "react";
import { FolderOpen } from "lucide-react";

import { getPackageDetails, type PackageDetails } from "../../api/engine";
import { Button } from "../../components";
import { BrowseEngine } from "../../components/BrowseEngine";
import { canPickFolder, isDesktopApp, pickPackages } from "../../lib/desktop";
import { errorText, withDetails } from "../../lib/errorText";
import { useTr, type Translator } from "../../state/lang";

/** Why a package picked on a game's page is not for it, or null when it can go to the PS4. */
export function pickedProblem(p: Pick<PackageDetails, "titleId" | "title" | "kind" | "version" | "onPs4" | "installedVersion">, titleId: string): { key: string; params?: Record<string, string> } | null {
  if (p.titleId.toUpperCase() !== titleId.toUpperCase()) {
    const name = [p.title, p.titleId].filter(Boolean).join(" · ");
    return name ? { key: "game_pick_other", params: { name } } : { key: "game_pick_unknown" };
  }
  if (p.kind === "update" && p.onPs4 === "older_or_same") return { key: "game_pick_not_newer", params: { version: p.version, have: p.installedVersion } };
  return null;
}

/**
 * "Choose a package file…" on a game's Updates and Add-ons tabs: one that is in none of the watched
 * folders (in Downloads, say) is read, checked to be this game's and newer than what the PS4 has, and
 * goes the way of any other package. The tabs said there was none and led nowhere.
 */
export function PickPackage({ titleId, addr, onPick }: { titleId: string; addr: string; onPick: (path: string) => void }) {
  const tr = useTr();
  const [reading, setReading] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const look = async (path: string) => {
    setNote(null);
    setReading(true);
    try {
      const wrong = pickedProblem(await getPackageDetails(path, addr), titleId);
      if (wrong) setNote(tr(wrong.key, wrong.params));
      else onPick(path);
    } catch (e) {
      setNote(errorText(tr, e));
    } finally {
      setReading(false);
    }
  };
  const label = tr("game_pick_file", undefined, "Choose a package file…");
  return (
    <div className="mt-3 flex flex-wrap items-center gap-3 text-sm" data-testid="game-pick-package">
      <span className="text-[var(--color-muted)]">{tr("game_pick_hint", undefined, "Have one somewhere else?")}</span>
      {isDesktopApp() && canPickFolder() ? (
        <Button size="sm" loading={reading} leftIcon={<FolderOpen size={14} aria-hidden />} onClick={() => void pickOne(tr, look, setNote)}>
          {label}
        </Button>
      ) : (
        <BrowseEngine kind="file" types={[".pkg", ".fpkg"]} disabled={reading} label={label} onPick={(p) => void look(p)} />
      )}
      {note && (
        <p role="alert" className="w-full text-[var(--color-warn)]">
          {note}
        </p>
      )}
    </div>
  );
}

async function pickOne(tr: Translator, look: (path: string) => Promise<void>, fail: (text: string) => void): Promise<void> {
  try {
    const [path] = await pickPackages(tr("game_pick_file"), tr("game_pick_file"));
    if (path) await look(path);
  } catch (e) {
    fail(withDetails(tr, "dialog_failed", e));
  }
}
