/**
 * Sends the picked games to one or more PS4s: each gets what it lacks (the game's package with
 * its update and add-ons) and the newer updates and add-ons of the games it has. A game a PS4
 * already has, up to date, is left alone.
 */
import { useState } from "react";
import { useNavigate } from "react-router";
import { Send } from "lucide-react";
import { getCollection } from "../../api/collection";
import { Button, Dialog } from "../../components";
import { logAction } from "../../lib/appLog";
import type { GridGame } from "../../lib/collectionView";
import { errorText } from "../../lib/errorText";
import { sendPlan } from "../../lib/sendGames";
import { useConsolesStore } from "../../state/consoles";
import { useInstallQueue } from "../../state/installQueue";
import { useTr } from "../../state/lang";
import { pushNotice } from "../../state/toasts";

export function SendManyModal({ games, addr, onClose, onSent }: { games: GridGame[]; addr?: string; onClose: () => void; onSent: () => void }) {
  const tr = useTr();
  const navigate = useNavigate();
  const consoles = useConsolesStore((s) => s.consoles);
  const add = useInstallQueue((s) => s.add);
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set(addr ? [addr] : []));
  const [busy, setBusy] = useState(false);

  const send = async () => {
    setBusy(true);
    for (const c of consoles.filter((x) => picked.has(x.addr))) {
      const name = c.name || c.addr;
      try {
        // What this PS4 has now.
        const lib = await getCollection(c.addr);
        const plan = sendPlan(lib, games, useInstallQueue.getState().items, c.addr);
        if (!lib.ps4) {
          pushNotice("critical", `${name}: ${lib.ps4Error ?? tr("console_no_answer")}`);
          continue;
        }
        add(c.addr, "computer", plan.paths);
        logAction(`games: ${plan.paths.length} package(s) of ${games.length} game(s) to an install list`);
        const parts = [tr("collection.sent_installs", { n: plan.paths.length })];
        if (plan.upToDate) parts.push(tr("collection.sent_uptodate", { n: plan.upToDate }));
        if (plan.nothing) parts.push(tr("collection.sent_nothing", { n: plan.nothing }));
        pushNotice(plan.paths.length > 0 ? "info" : "warn", `${tr("collection.sent_title", { name })}: ${parts.join(" · ")}`, {
          label: tr("library_see_install"),
          onClick: () => void navigate("/send"),
        });
      } catch (e) {
        pushNotice("critical", `${name}: ${errorText(tr, e)}`);
      }
    }
    setBusy(false);
    onSent();
  };

  return (
    <Dialog
      title={tr("collection.send_many_title", { n: games.length })}
      onClose={busy ? () => undefined : onClose}
      footer={
        <div className="flex justify-end gap-2">
          <Button onClick={onClose} disabled={busy}>
            {tr("cancel")}
          </Button>
          <Button variant="primary" leftIcon={<Send size={13} aria-hidden />} loading={busy} disabled={picked.size === 0 || games.length === 0} onClick={() => void send()}>
            {tr("collection.send_many_go", { n: picked.size })}
          </Button>
        </div>
      }
    >
      <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("games_send_many_body")}</p>
      {consoles.length === 0 ? (
        <p className="text-sm text-[var(--color-warn)]">{tr("collection_no_ps4")}</p>
      ) : (
        <div className="grid gap-2">
          {consoles.map((c) => (
            <label key={c.addr} className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                className="h-4 w-4 accent-[var(--color-accent)]"
                checked={picked.has(c.addr)}
                disabled={busy}
                onChange={(e) =>
                  setPicked((prev) => {
                    const next = new Set(prev);
                    if (e.target.checked) next.add(c.addr);
                    else next.delete(c.addr);
                    return next;
                  })
                }
              />
              <span>{c.name && c.name !== c.addr ? `${c.name} · ${c.addr}` : c.addr}</span>
            </label>
          ))}
        </div>
      )}
    </Dialog>
  );
}
