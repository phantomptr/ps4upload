/** What a save backup shows: a picture from around then, and what the game said about the save. */
import { useState } from "react";
import { Clock } from "lucide-react";

import { saveMomentUrl, type SaveMoment } from "../api/engine";
import { playedFor } from "../lib/playedFor";
import { useTr } from "../state/lang";
import { Dialog } from "./Dialog";

/** A backup's picture: small in the list, larger on a click. Nothing when there is none, or when
 *  it can no longer be read. */
export function MomentPicture({ folder, moment, when }: { folder: string; moment?: SaveMoment; when: string }) {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  const [gone, setGone] = useState(false);
  if (!moment?.picture || gone) return null;
  const src = saveMomentUrl(folder, moment.picture);
  const what = tr(moment.screenshot ? "save_moment_screenshot" : "save_moment_icon", { when });
  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        title={what}
        aria-label={what}
        className="shrink-0 overflow-hidden rounded border border-[var(--color-border)]"
        data-testid="save-moment-picture"
      >
        <img src={src} alt="" loading="lazy" draggable={false} onError={() => setGone(true)} className="h-12 w-20 object-cover" />
      </button>
      {open && (
        <Dialog title={what} onClose={() => setOpen(false)}>
          <img src={src} alt={moment.words ?? what} className="mx-auto mb-3 max-h-[60vh] w-full rounded object-contain" />
          <MomentWords moment={moment} />
        </Dialog>
      )}
    </>
  );
}

/** What the game said about the save, and how long the game had been played by then. */
export function MomentWords({ moment }: { moment?: SaveMoment }) {
  const tr = useTr();
  if (!moment?.words && !moment?.playSecs) return null;
  return (
    <div className="min-w-0 text-sm" data-testid="save-moment-words">
      {/* The game's own text, in whatever language it writes. */}
      {moment.words && (
        <p className="[overflow-wrap:anywhere]" dir="auto">
          {moment.words}
        </p>
      )}
      {moment.playSecs !== undefined && (
        <p className="flex items-center gap-1 text-xs text-[var(--color-muted)]">
          <Clock size={11} className="shrink-0" aria-hidden />
          {tr("save_moment_played", { time: playedFor(moment.playSecs) })}
        </p>
      )}
    </div>
  );
}
