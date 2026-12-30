// Esc while the stream fills the screen: a quick press is the game's, holding it leaves.
//
// The web view may not let the page see the key at all. Chromium ends a pointer lock on
// Esc itself, before the page, unless the page has the browser's own full screen and its keyboard
// lock. Measured in Chromium 161 with real key presses: the lock ends and neither the keydown nor
// the keyup arrives. The desktop app fills the screen with its window, so it has no keyboard lock:
// Esc took the mouse away, and the game never got it. So a lock that ends by itself in full screen
// with no Esc seen counts as a quick Esc. (On Windows the app keeps Esc for the page: escKeeper.ts.)

/** How long Esc is held in full screen to leave it (a shorter press is the game's button). */
export const ESC_HOLD_MS = 700;
/** A lock ended by the web view waits this long for the Esc that ended it, before it counts as
 *  an Esc the page never got. */
export const ESC_GUESS_MS = 120;

export interface EscPress {
  /** The picture had the mouse when Esc went down. */
  captured: boolean;
  /** The page never got the key: the web view took it and ended the pointer lock. */
  taken: boolean;
}

export class FullScreenEsc {
  private hold: { timer: ReturnType<typeof setTimeout>; left: boolean; press: EscPress; tap: boolean } | null = null;
  private guess: ReturnType<typeof setTimeout> | null = null;
  private lastDown = -Infinity;

  constructor(
    private on: { quick: (p: EscPress) => void; held: (p: EscPress) => void },
    private now: () => number = () => performance.now(),
  ) {}

  /** Esc went down (or repeats). A repeat without its first press is an Esc the web view took:
   *  holding it still leaves, but letting go is not a second press for the game. */
  down(captured: boolean, repeat = false): void {
    this.lastDown = this.now();
    if (this.hold) return;
    if (!repeat) this.forgetGuess();
    const press = { captured, taken: repeat };
    const hold = {
      left: false,
      press,
      tap: !repeat,
      timer: setTimeout(() => {
        hold.left = true;
        this.on.held(press);
      }, ESC_HOLD_MS),
    };
    this.hold = hold;
  }

  up(): void {
    const h = this.hold;
    this.dropHold();
    if (h && !h.left && h.tap) this.on.quick(h.press);
  }

  /** The web view ended the pointer lock, which the picture had. */
  lockTaken(): void {
    if (this.hold || this.now() - this.lastDown < ESC_GUESS_MS) return;
    this.forgetGuess();
    this.guess = setTimeout(() => {
      this.guess = null;
      this.on.quick({ captured: true, taken: true });
    }, ESC_GUESS_MS);
  }

  /** The lock did not end by Esc after all (the window lost the focus, a release). */
  forgetGuess(): void {
    if (this.guess !== null) clearTimeout(this.guess);
    this.guess = null;
  }

  private dropHold(): void {
    if (this.hold) clearTimeout(this.hold.timer);
    this.hold = null;
  }

  /** Full screen was left, or the picture is gone. */
  reset(): void {
    this.dropHold();
    this.forgetGuess();
  }
}
