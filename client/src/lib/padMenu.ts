// TV mode on a computer with only a controller in hand: the D-pad and left stick move between the
// app's controls, Cross presses one and Circle goes back. A TV box turns a controller into arrow
// keys by itself (lib/tvNav); a computer does not. Off while Play has the controller.
import { useTvModeStore } from "../state/tvMode";
import { useRemotePlayStore } from "../state/remotePlay";
import { candidates, handleTvKey, isTvDevice, navRoot, nextFocus, type Direction } from "./tvNav";

export type MenuPress = Direction | "ok" | "back";

const STICK = 0.6;
/** Held this long a direction repeats, then this often. */
const REPEAT_AFTER_MS = 400;
const REPEAT_MS = 130;
const LOOK_MS = 40;

const BUTTONS: [number, MenuPress][] = [
  [12, "up"],
  [13, "down"],
  [14, "left"],
  [15, "right"],
  [0, "ok"],
  [1, "back"],
];

/** What the controllers hold now. */
export function heldPresses(pads: ReadonlyArray<Pick<Gamepad, "buttons" | "axes" | "connected"> | null>): Set<MenuPress> {
  const out = new Set<MenuPress>();
  for (const p of pads) {
    if (!p?.connected) continue;
    for (const [i, what] of BUTTONS) if (p.buttons[i]?.pressed) out.add(what);
    const [x = 0, y = 0] = p.axes;
    if (x < -STICK) out.add("left");
    if (x > STICK) out.add("right");
    if (y < -STICK) out.add("up");
    if (y > STICK) out.add("down");
  }
  return out;
}

/** Turns what is held, look after look, into presses: one when it starts, then again while a
 *  direction stays held. What was held at the first look is not a press. */
export function pressCounter(): (held: ReadonlySet<MenuPress>, now: number) => MenuPress[] {
  let next: Map<MenuPress, number> | null = null;
  return (held, now) => {
    const was: Map<MenuPress, number> | null = next;
    const out: MenuPress[] = [];
    next = new Map();
    for (const p of held) {
      const at = was?.get(p);
      const repeats = p !== "ok" && p !== "back";
      if (at === undefined) {
        if (was) out.push(p);
        next.set(p, was && repeats ? now + REPEAT_AFTER_MS : Infinity);
      } else if (now >= at) {
        out.push(p);
        next.set(p, now + REPEAT_MS);
      } else next.set(p, at);
    }
    return out;
  };
}

/** Left and Right on a list or a slider change it; true when they did. */
function changes(el: Element | null, dir: Direction): boolean {
  if (dir === "up" || dir === "down") return false;
  if (el instanceof HTMLSelectElement) {
    const i = el.selectedIndex + (dir === "right" ? 1 : -1);
    if (i < 0 || i >= el.options.length) return true;
    el.selectedIndex = i;
    el.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  }
  if (el instanceof HTMLInputElement && el.type === "range") {
    if (dir === "right") el.stepUp();
    else el.stepDown();
    el.dispatchEvent(new Event("input", { bubbles: true }));
    return true;
  }
  return false;
}

function key(name: string): KeyboardEvent {
  const e = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true });
  (document.activeElement ?? document.body).dispatchEvent(e);
  return e;
}

function act(p: MenuPress): void {
  const on = document.activeElement as HTMLElement | null;
  if (p === "ok") {
    if (on && on !== document.body) on.click();
    return;
  }
  if (p === "back") {
    if (!key("Escape").defaultPrevented && !document.documentElement.dataset.tvMode) window.history.back();
    return;
  }
  if (changes(on, p)) return;
  // A list and a text box keep the arrow keys; a controller still has to get past them.
  if (on && /^(SELECT|TEXTAREA|INPUT)$/.test(on.tagName)) {
    const all = candidates(navRoot(document)).filter((c) => c.el !== on);
    const to = nextFocus(on.getBoundingClientRect(), all, p);
    to?.focus();
    to?.scrollIntoView?.({ block: "nearest" });
    return;
  }
  const e = key({ up: "ArrowUp", down: "ArrowDown", left: "ArrowLeft", right: "ArrowRight" }[p]);
  if (!e.defaultPrevented) handleTvKey(e);
}

/** A stream is on show: the controllers are the game's. */
function playHasPads(): boolean {
  const s = useRemotePlayStore.getState();
  return !!s.stream && s.onScreen;
}

/** Once, at start-up. */
export function installPadMenu(): void {
  if (typeof navigator === "undefined" || typeof navigator.getGamepads !== "function" || isTvDevice()) return;
  let count = pressCounter();
  let idle = true;
  setInterval(() => {
    const on = useTvModeStore.getState().pref === true && !playHasPads() && document.hasFocus();
    if (!on) {
      // Started over: what is held when it comes on again (Circle that left Play) is no press.
      if (!idle) count = pressCounter();
      idle = true;
      return;
    }
    idle = false;
    let pads: ReadonlyArray<Gamepad | null> = [];
    try {
      pads = navigator.getGamepads();
    } catch {
      // Not on a page that is not secure.
    }
    for (const p of count(heldPresses(pads), performance.now())) act(p);
  }, LOOK_MS);
}
