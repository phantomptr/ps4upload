/** The game as the selected PS4 has it: its versions, size and place, saving its package files,
 *  and uninstalling it. Play and Close game are on its console row. */
import { useState } from "react";
import { Gamepad2, HardDriveDownload, Trash2 } from "lucide-react";
import type { CollectionTitle } from "../../api/collection";
import { EngineError, uninstall } from "../../api/engine";
import { Button, Card, ErrorCard, OpenConnectionLink, useConfirm } from "../../components";
import { logAction } from "../../lib/appLog";
import { errorText, needsConnection } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { formatInstalled } from "../../lib/games";
import { hasFullCopy } from "../../lib/spacePlan";
import { errorWords, useActivity } from "../../state/activity";
import { useLangStore, useTr } from "../../state/lang";
import { CardTitle } from "./CardTitle";
import { GameLocations, useStoredPlaces } from "./GameLocations";
import { InstalledFiles } from "./InstalledFiles";

export function OnThisPs4Card({
  addr,
  consoleName,
  title: t,
  running,
  onChanged,
}: {
  addr: string;
  consoleName: string;
  title: CollectionTitle;
  running: boolean;
  /** After an uninstall: read the PS4 again. */
  onChanged: () => void;
}) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const { confirm, dialog } = useConfirm();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [files, setFiles] = useState(false);
  const i = t.installed;
  // Looked for again when its installation changes.
  const stored = useStoredPlaces(addr, t.titleId, {
    extended: i?.location === "extended",
    addOns: (i?.addOns ?? 0) > 0,
    stamp: i ? `${i.version}|${i.installedAt}|${i.addOns}` : "",
  });
  if (!i) return null;

  const remove = async () => {
    const noCopy = t.kind === "game" && !hasFullCopy(t);
    const yes = await confirm({
      title: tr("installed_uninstall_confirm_title", { name: t.name }),
      body: (
        <>
          <span className="block">{tr("games_uninstall_confirm", { name: t.name })}</span>
          {noCopy && <span className="mt-2 block">{tr("installed_uninstall_no_copy")}</span>}
        </>
      ),
      danger: true,
      confirmLabel: tr("games_uninstall_yes"),
    });
    if (!yes) return;
    setBusy(true);
    setError(null);
    logAction(`games: uninstall ${t.titleId}`);
    const { start, finish } = useActivity.getState();
    const act = start("uninstall", t.name || t.titleId, { addr, detail: t.titleId, totalBytes: i.size || undefined });
    try {
      await uninstall(addr, t.titleId, "game");
      finish(act, "done");
      onChanged();
    } catch (e) {
      // Not installed any more is what was asked for.
      if (e instanceof EngineError && e.reason === "not_found") {
        finish(act, "done");
        onChanged();
      } else {
        finish(act, "failed", { error: errorWords(e) });
        setError(e);
      }
    } finally {
      setBusy(false);
    }
  };

  const rows: [string, string, boolean?][] = [
    [tr("games_version"), i.version || "—", true],
    [tr("games_size"), formatBytes(i.size), true],
    // The PS4's own word for the drive, until the place itself is known.
    ...(stored.places.some((p) => p.what === "game")
      ? []
      : ([[tr("games_location"), tr(i.location === "extended" ? "games_location_extended" : "games_location_internal")]] as [string, string][])),
    ...(i.installedAt ? ([[tr("games_installed"), formatInstalled(i.installedAt, lang)]] as [string, string][]) : []),
    ...(i.contentId ? ([[tr("games_content_id"), i.contentId, true]] as [string, string, boolean][]) : []),
    [tr("collection_addons_title"), String(i.addOns)],
  ];
  return (
    <Card>
      {dialog}
      <div data-testid="game-on-this-ps4">
        <CardTitle icon={Gamepad2}>{tr("game_tab_on", { name: consoleName })}</CardTitle>
        <dl className="my-4 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
          {rows.map(([label, value, ltr]) => (
            <div key={label} className="contents">
              <dt className="text-[var(--color-muted)]">{label}</dt>
              <dd className="min-w-0 break-all" dir={ltr ? "ltr" : undefined}>
                {value}
              </dd>
            </div>
          ))}
        </dl>
        <GameLocations {...stored} />
        {error !== null && (
          <div className="mb-3">
            <ErrorCard words={errorText(tr, error)} action={needsConnection(error) ? <OpenConnectionLink /> : undefined} />
          </div>
        )}
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" leftIcon={<HardDriveDownload size={13} aria-hidden />} onClick={() => setFiles(true)} title={tr("game_files_hint")}>
            {tr("game_files_button")}
          </Button>
          <Button
            size="sm"
            variant="danger"
            leftIcon={<Trash2 size={13} aria-hidden />}
            loading={busy}
            disabled={busy || running}
            title={running ? tr("library_close_game_first") : undefined}
            onClick={() => void remove()}
          >
            {tr("games_uninstall")}
          </Button>
        </div>
      </div>
      {files && <InstalledFiles addr={addr} titleId={t.titleId} name={t.name} onClose={() => setFiles(false)} />}
    </Card>
  );
}
