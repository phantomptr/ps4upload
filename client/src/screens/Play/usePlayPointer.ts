import { useEffect, useRef, useState, type RefObject } from "react";

import { captureState, isCaptured, onBrowserUnlock, releaseCapture, requestCapture, showCursorAgain, subscribeCapture } from "../../lib/pointerCapture";
import { keepEscFor } from "../../lib/escKeeper";
import { useGameControlsStore } from "../../state/gameControls";
import { docFullscreen } from "./immersive";

/** The mouse captured on the picture: whether it is, and giving it back. */
export interface PlayPointer {
  captured: boolean;
  /** Captured: the stream's bar stays away (a move of the mouse is the game's). */
  locked: boolean;
  /** The web view ended the lock itself (Esc) and the picture still has the keys: the bar stays away
   *  too, over a cursor that is hidden. */
  taken: boolean;
  /** Mouse aim is on and the mouse is not captured yet: the picture says to click it. */
  captureHint: boolean;
  release: (reason: string) => void;
}

/** `full`: the picture fills the screen. `onLockTaken`: the web view ended the lock itself there (Esc). */
export function usePlayPointer(
  stage: RefObject<HTMLElement | null>,
  playing: boolean,
  full: boolean,
  onLockTaken: () => void,
): PlayPointer {
  const [captured, setCaptured] = useState(false);
  const [taken, setTaken] = useState(false);
  useEffect(() => {
    const look = () => {
      setCaptured(isCaptured(stage.current));
      setTaken(!!captureState().taken && captureState().engaged === stage.current);
    };
    look();
    return subscribeCapture(look);
  }, [stage]);
  const now = useRef({ full, onLockTaken });
  useEffect(() => {
    now.current = { full, onLockTaken };
  });
  // The Windows app keeps Esc from the web view meanwhile, which would end the lock.
  useEffect(() => {
    const el = stage.current;
    return full && captured && el ? keepEscFor(el) : undefined;
  }, [full, captured, stage]);
  // Elsewhere the lock is gone after Esc where the picture fills the screen without the browser's own
  // full screen. The mouse is taken again with the next key or click: a new lock needs one, and right
  // after Esc it is refused.
  useEffect(
    () =>
      onBrowserUnlock((el) => {
        if (el !== stage.current || !el.isConnected || !now.current.full || docFullscreen() || !document.hasFocus()) return false;
        now.current.onLockTaken();
        return true;
      }),
    [stage],
  );
  useEffect(() => {
    if (captured || !full || !playing) {
      if (!captured) showCursorAgain();
      return;
    }
    const again = (e: KeyboardEvent) => {
      const el = stage.current;
      if (!captureState().taken || !el || !el.contains(document.activeElement)) return;
      if (e.repeat || e.ctrlKey || e.altKey || e.metaKey || e.code === "Escape") return;
      requestCapture(el);
    };
    document.addEventListener("keydown", again, true);
    window.addEventListener("blur", showCursorAgain);
    return () => {
      document.removeEventListener("keydown", again, true);
      window.removeEventListener("blur", showCursorAgain);
    };
  }, [captured, full, playing, stage]);
  const aim = useGameControlsStore((s) => (s.title ? !!s.byTitle[s.title]?.mouse : false));
  return { captured, locked: captured, taken, captureHint: playing && aim && !captured, release: releaseCapture };
}
