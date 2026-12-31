/** The helper as a file, for starting it without this app: one .bin for a jailbreak page, a payload
 *  sender or a USB stick, and the .elf for an ELF loader that runs already (engine one_file.rs). */
import { useState } from "react";
import { Download } from "lucide-react";
import { helperFileUrl } from "../api/engine";
import { logAction } from "../lib/appLog";
import { downloadBlob, saveBinaryFile } from "../lib/desktop";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";

/** The one file that starts the ELF loader and the helper. */
export const HELPER_BIN = "ps4upload-helper.bin";
const HELPER_ELF = "ps4upload-helper.elf";

export function HelperFiles() {
  const tr = useTr();
  const [busy, setBusy] = useState<"bin" | "elf" | null>(null);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);

  const save = async (kind: "bin" | "elf") => {
    setBusy(kind);
    setNote(null);
    logAction(`save the helper as a file: ${kind}`);
    try {
      const name = kind === "bin" ? HELPER_BIN : HELPER_ELF;
      const path = await saveBinaryFile(name, tr("helper_file_title"), await downloadBlob(helperFileUrl(kind)));
      // Closed the dialog: nothing to say. A browser says itself where it went.
      if (path) setNote({ ok: true, text: tr("helper_file_saved", { path }) });
    } catch (e) {
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(null);
    }
  };

  return (
    <Card title={tr("helper_file_title")}>
      <div className="flex flex-col gap-4 text-sm" data-testid="helper-files">
        <p className="text-[var(--color-muted)]">
          {tr("helper_file_hint")} {tr("np_untested")}
        </p>
        <div className="flex flex-col items-start gap-2">
          <Button variant="primary" onClick={() => void save("bin")} loading={busy === "bin"} disabled={busy !== null} leftIcon={<Download className="h-4 w-4" aria-hidden />}>
            {tr("helper_file_save", { name: HELPER_BIN })}
          </Button>
          <p>{tr("helper_file_bin_note")}</p>
        </div>
        <div className="flex flex-col items-start gap-2">
          <Button onClick={() => void save("elf")} loading={busy === "elf"} disabled={busy !== null} leftIcon={<Download className="h-4 w-4" aria-hidden />}>
            {tr("helper_file_save", { name: HELPER_ELF })}
          </Button>
          <p>{tr("helper_file_elf_note")}</p>
        </div>
        {note && (
          <p role={note.ok ? "status" : "alert"} className={note.ok ? "break-words text-[var(--color-good)]" : "error-text text-[var(--color-bad)]"}>
            {note.text}
          </p>
        )}
      </div>
    </Card>
  );
}
