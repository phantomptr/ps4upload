import { useEffect, useRef, useState } from "react";
import clsx from "clsx";
import { Loader2, RefreshCw } from "lucide-react";
import { canReachThisComputer, preflightInstall, type Preflight } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { canCopyFirst, packageName } from "../lib/install";
import { checkedOrder, gamesOverGames } from "../lib/installOrder";
import { preflightLines, splitPreflight } from "../lib/preflight";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Callout } from "./Callout";
import { Dialog } from "./Dialog";

type Checked = { state: "checking" } | { state: "done"; result: Preflight; reaches: boolean } | { state: "failed"; err: unknown };

/**
 * Checks packages from this computer against the PS4 before they go on the install list: room
 * on its storage, its firmware, what it already has, and the game for an update or add-on. When
 * everything passes they are added at once; otherwise the results are shown and the person
 * chooses: all of them anyway, only the ones without problems, or none. They are added games
 * first, then updates, then add-ons. A game that is there already, or twice in the list (a game and
 * its backport), can be installed over it.
 *
 * Whether the PS4 can download from this computer is asked too, now and not after an hour in the
 * queue: when it can't, the way that needs no firewall change is the main button.
 */
export function PreflightDialog({
  addr,
  paths,
  onAdd,
  onClose,
}: {
  addr: string;
  paths: string[];
  onAdd: (paths: string[], over: string[]) => void;
  onClose: () => void;
}) {
  const tr = useTr();
  const [checked, setChecked] = useState<Checked>({ state: "checking" });
  const [over, setOver] = useState(false);

  // Results the person is asked about stay as they are: this runs again when the screen is shown
  // again, and packages that pass by then must not be added without the answer.
  const answered = useRef(false);
  const [round, setRound] = useState(0);
  const again = () => {
    answered.current = false;
    setChecked({ state: "checking" });
    setRound((n) => n + 1);
  };
  useEffect(() => {
    if (answered.current) return;
    let gone = false;
    Promise.all([preflightInstall(addr, paths), canReachThisComputer(addr, { quiet: true }).catch(() => true)]).then(
      ([result, reaches]) => {
        if (gone) return;
        if (result.ok && reaches && gamesOverGames(result.items).twice.length === 0) {
          logAction(`install: checks passed for ${paths.length} package(s)`);
          onAdd(checkedOrder(paths, result.items), []);
          onClose();
          return;
        }
        answered.current = true;
        setChecked({ state: "done", result, reaches });
      },
      (err: unknown) => {
        if (gone) return;
        answered.current = true;
        setChecked({ state: "failed", err });
      },
    );
    return () => {
      gone = true;
    };
    // Checked once per opening: the parent opens a new dialog for new packages.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [round]);

  const items = checked.state === "done" ? checked.result.items : null;
  const same = items ? gamesOverGames(items) : { installed: [], twice: [] };
  const overable = [...new Set([...same.installed, ...same.twice])];
  const add = (list: string[]) => {
    onAdd(items ? checkedOrder(list, items) : list, over ? overable : []);
    onClose();
  };

  const blocked = checked.state === "done" && !checked.reaches;
  const byCopy = blocked && paths.every(canCopyFirst);
  const split = checked.state === "done" ? splitPreflight(checked.result) : null;

  return (
    <Dialog title={tr("preflight_title")} onClose={onClose}>
      <div className="flex flex-col gap-3">
        {checked.state === "checking" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("preflight_checking", { count: paths.length })}
          </p>
        )}
        {checked.state === "failed" && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-warn)]">
            {tr("preflight_failed", { error: errorText(tr, checked.err) })}
          </p>
        )}
        {blocked && (
          <Callout
            tone="warn"
            title={tr("err_cannot_reach_computer")}
            action={
              <Button size="sm" leftIcon={<RefreshCw className="h-3.5 w-3.5" aria-hidden />} onClick={again}>
                {tr("check_again")}
              </Button>
            }
          >
            {byCopy ? tr("install_by_copy_hint") : undefined}
          </Callout>
        )}
        {checked.state === "done" && split && (
          <>
            {split.flagged.length > 0 && (
              <p className="text-sm">
                {tr("preflight_found", { count: split.flagged.length, total: paths.length })}
              </p>
            )}
            {checked.result.free !== null && (
              <p className="text-xs text-[var(--color-muted)]">
                {tr("preflight_space_line", {
                  need: formatBytes(checked.result.need),
                  free: formatBytes(checked.result.free),
                })}
              </p>
            )}
            <ul className="flex max-h-72 flex-col gap-2 overflow-y-auto">
              {split.flagged.map((item) => (
                <li key={item.path} className="rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2">
                  <p className="truncate text-sm font-medium" dir="auto" title={item.path}>
                    {item.pkg?.title || item.file || packageName(item.path)}
                  </p>
                  <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                    {item.file || packageName(item.path)}
                  </p>
                  <ul className="mt-1 flex flex-col gap-0.5">
                    {preflightLines(item).map((l) => (
                      <li
                        key={l.key}
                        className={clsx(
                          "text-sm",
                          l.tone === "warn" ? "text-[var(--color-warn)]" : "text-[var(--color-muted)]",
                        )}
                      >
                        {tr(l.key, l.params)}
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ul>
            {same.twice.length > 0 && (
              <div className="text-sm">
                <p>{tr("preflight_same_game")}</p>
                <ul className="mt-1 font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                  {same.twice.map((p) => (
                    <li key={p} className="truncate" title={p}>
                      {packageName(p)}
                    </li>
                  ))}
                </ul>
              </div>
            )}
            {overable.length > 0 && (
              <label className="flex items-start gap-2 text-sm">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={over}
                  onChange={(e) => setOver(e.target.checked)}
                  data-testid="preflight-over"
                />
                <span>{tr("preflight_over")}</span>
              </label>
            )}
          </>
        )}
        {checked.state !== "checking" && (
          <div className="flex flex-wrap justify-end gap-2">
            <Button onClick={onClose}>{tr("cancel")}</Button>
            {split && split.clear.length > 0 && split.flagged.length > 0 && (
              <Button onClick={() => add(split.clear)}>{tr("preflight_add_clear", { count: split.clear.length })}</Button>
            )}
            <Button variant={byCopy ? "secondary" : "primary"} onClick={() => add(paths)}>
              {split?.flagged.length === 0 && !blocked ? tr("add") : tr("preflight_add_anyway", { count: paths.length })}
            </Button>
            {byCopy && (
              <Button
                variant="primary"
                onClick={() => {
                  useInstallQueue.getState().addByCopy(addr, items ? checkedOrder(paths, items) : paths);
                  onClose();
                }}
              >
                {tr("install_by_copy")}
              </Button>
            )}
          </div>
        )}
      </div>
    </Dialog>
  );
}
