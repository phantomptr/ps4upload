/** Letting GoldHEN start the ELF loader at every boot: the right one for this PS4 put in the folder
 *  its LaunchPad lists, and what to press there. */
import { useState } from "react";
import { Link } from "react-router";
import { Upload } from "lucide-react";
import { createTransfer, downloadPayload, listPayloadSources, makeDir, ownElfLoader } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { elfLoaderFile } from "../lib/loaderStart";
import { localBaseName } from "../lib/ps4Path";
import { followTransfers, useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { useLoaderChoice } from "../state/ps4Firmware";
import { Button } from "./Button";

/** Where LaunchPad looks for payloads. */
const FOLDER = "/data/payloads";

export function GoldhenAutoRun({ addr, folded = false }: { addr: string; /** Closed until it is wanted, on the PS4's card. */ folded?: boolean }) {
  const tr = useTr();
  const { choice } = useLoaderChoice(addr);
  const [busy, setBusy] = useState(false);
  const [added, setAdded] = useState(false);
  const [error, setError] = useState("");
  // No loader for this firmware (or none known): nothing to put there.
  if (choice.kind === "none" || choice.kind === "ask") return null;

  const put = async () => {
    setBusy(true);
    setError("");
    logAction("setup: the ELF loader for GoldHEN's LaunchPad");
    try {
      const src = await elfLoaderFile(choice, { sources: () => listPayloadSources(), download: (id, tag) => downloadPayload(id, tag), own: () => ownElfLoader() });
      // It is there already on most PS4s; if it can't be made, the upload says why.
      await makeDir(addr, FOLDER, { quiet: true }).catch(() => undefined);
      const id = await createTransfer(addr, src, FOLDER);
      followTransfers(useActivity.getState().start("upload", localBaseName(src), { addr, detail: FOLDER, transfers: [id] }), [id]);
      setAdded(true);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const body = (
    <>
      <p className="text-[var(--color-muted)]">{tr("goldhen_auto_steps")}</p>
      <Button onClick={() => void put()} loading={busy} disabled={added} leftIcon={<Upload className="h-4 w-4" aria-hidden />}>
        {tr("goldhen_auto_put")}
      </Button>
      {added && (
        <p role="status" className="text-[var(--color-good)]">
          {tr("upload_added", { count: 1 })}{" "}
          <Link to="/tasks?view=now" className="font-medium underline underline-offset-2">
            {tr("open_transfers")}
          </Link>
        </p>
      )}
      {error && (
        <p role="alert" className="error-text text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </>
  );
  if (folded) {
    return (
      <details className="text-sm" data-testid="goldhen-autorun">
        <summary className="cursor-pointer text-[var(--color-muted)]">{tr("goldhen_auto_title")}</summary>
        <div className="mt-2 flex flex-col items-start gap-2">{body}</div>
      </details>
    );
  }
  return (
    <div className="flex flex-col items-start gap-2 rounded-[var(--radius-field)] border border-[var(--glass-edge)] p-3 text-sm" data-testid="goldhen-autorun">
      <span className="font-medium">{tr("goldhen_auto_title")}</span>
      {body}
    </div>
  );
}
