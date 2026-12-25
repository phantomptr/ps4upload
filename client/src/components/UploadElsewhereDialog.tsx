/**
 * Another folder on the PS4 for an upload whose name is taken where it was going: drives (with
 * their free space), then browse. Says where it lands (the folder plus its name), and refuses the
 * folder it was going to. Used by the upload's "already there" question (state/uploadTo) and by a
 * copy that failed because the name was taken (Transfers).
 *
 *   const elsewhere = useUploadElsewhere();
 *   const folder = await elsewhere.pick(addr, dest, name);   // null: cancelled
 *   … {elsewhere.dialog}
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { join, normalize } from "../lib/ps4Path";
import { useTr } from "../state/lang";
import { Ps4FolderDialog } from "./FolderPick";

type Ask = { addr: string; dest: string; name: string; done: (folder: string | null) => void };

/** Where an upload named `name` lands in `folder`. */
export function landsIn(folder: string, name: string): string {
  return name ? join(normalize(folder), name) : normalize(folder);
}

export function useUploadElsewhere(): {
  pick: (addr: string, dest: string, name: string) => Promise<string | null>;
  dialog: ReactNode;
} {
  const tr = useTr();
  const [ask, setAsk] = useState<Ask | null>(null);
  const open = useRef<Ask | null>(null);
  const pick = useCallback(
    (addr: string, dest: string, name: string) =>
      new Promise<string | null>((done) => {
        // One at a time: a second question answers the first with nothing.
        open.current?.done(null);
        const next: Ask = { addr, dest, name, done };
        open.current = next;
        setAsk(next);
      }),
    [],
  );
  // Leaving the page closes the window and answers its question with nothing. Left open, it was there
  // again on the way back, and a folder picked in it went nowhere.
  useEffect(
    () => () => {
      open.current?.done(null);
      open.current = null;
      setAsk(null);
    },
    [],
  );
  const end = (folder: string | null) => {
    open.current = null;
    ask?.done(folder);
    setAsk(null);
  };
  const dialog = ask ? (
    <Ps4FolderDialog
      key={`${ask.addr}:${ask.dest}`}
      addr={ask.addr}
      title={tr("upload_elsewhere_title")}
      start={normalize(ask.dest) || "/data"}
      confirmLabel={tr("upload_elsewhere_here")}
      note={(folder) =>
        normalize(folder) === normalize(ask.dest)
          ? { text: tr("upload_elsewhere_same"), bad: true }
          : { text: tr("upload_elsewhere_lands", { path: landsIn(folder, ask.name) }), bad: false }
      }
      onClose={() => end(null)}
      onPick={(folder) => end(normalize(folder))}
    />
  ) : null;
  return { pick, dialog };
}
