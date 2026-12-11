import { useEffect, useState, type RefObject } from "react";

import { isCaptured, releaseCapture, subscribeCapture } from "../../lib/pointerCapture";
import { useGameControlsStore } from "../../state/gameControls";

/** The mouse captured on the picture: whether it is, and giving it back. */
export interface PlayPointer {
  captured: boolean;
  /** Captured: the stream's bar stays away (a move of the mouse is the game's). */
  locked: boolean;
  /** Mouse aim is on and the mouse is not captured yet: the picture says to click it. */
  captureHint: boolean;
  release: (reason: string) => void;
}

export function usePlayPointer(stage: RefObject<HTMLElement | null>, playing: boolean): PlayPointer {
  const [captured, setCaptured] = useState(false);
  useEffect(() => {
    const look = () => setCaptured(isCaptured(stage.current));
    look();
    return subscribeCapture(look);
  }, [stage]);
  const aim = useGameControlsStore((s) => (s.title ? !!s.byTitle[s.title]?.mouse : false));
  return { captured, locked: captured, captureHint: playing && aim && !captured, release: releaseCapture };
}
