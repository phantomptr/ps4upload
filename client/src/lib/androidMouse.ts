// A mouse (or a keyboard cover's touchpad) connected to an Android phone or tablet, held by the app
// while it plays the PS4 (MainActivity, step 12 of scripts/release/android-postinit-patch.sh). The
// WebView never grants a pointer lock, so without this Android's own pointer moved over the picture
// and a double click there left full screen. A no-op everywhere the bridge is absent.

interface MouseBridge {
  setActive(active: boolean): void;
}

/** One event: movement, the buttons held (MouseEvent.buttons) and Shift, or a key the app took for
 *  Android's own (Esc). */
export interface NativeMouse {
  dx?: number;
  dy?: number;
  b?: number;
  shift?: boolean;
  key?: string;
  down?: boolean;
}

type Win = { PS4UploadMouse?: MouseBridge; __ps4uMouse?: (m: NativeMouse) => void };

const win = () => (typeof window === "undefined" ? undefined : (window as unknown as Win));

/** MouseEvent.buttons bit → MouseEvent.button. */
const BUTTONS: ReadonlyArray<readonly [number, number]> = [
  [1, 0],
  [2, 2],
  [4, 1],
  [8, 3],
  [16, 4],
];

/** The Android app can hold the mouse for the page. */
export function hasAndroidMouse(): boolean {
  return !!win()?.PS4UploadMouse;
}

/** Holds the mouse until the returned stop. What it does arrives on `el` as the events a captured
 *  mouse gives in a browser, so what plays with one (mouse aim, Shift + drag, the way out) needs to
 *  know nothing of Android. */
export function holdAndroidMouse(el: Element): () => void {
  const w = win();
  if (!w?.PS4UploadMouse) return () => {};
  let held = 0;
  let shiftKey = false;
  const init = (more: MouseEventInit): MouseEventInit => {
    // A held mouse has no place of its own: the middle, so a Shift + drag has room every way.
    const r = el.getBoundingClientRect();
    return {
      bubbles: true,
      cancelable: true,
      clientX: r.left + r.width / 2,
      clientY: r.top + r.height / 2,
      shiftKey,
      buttons: held,
      ...more,
    };
  };
  const mouse = (type: string, more: MouseEventInit) => el.dispatchEvent(new MouseEvent(type, init(more)));
  const pointer = (type: string, more: MouseEventInit) =>
    el.dispatchEvent(new PointerEvent(type, { ...init(more), pointerId: 1, pointerType: "mouse", isPrimary: true }));
  const setButtons = (bits: number, click: boolean) => {
    for (const [bit, button] of BUTTONS) {
      if (!((held ^ bits) & bit)) continue;
      const before = held;
      held ^= bit;
      const down = !!(held & bit);
      // As in a browser: one pointerdown for the first button, one pointerup after the last.
      if (down && !before) pointer("pointerdown", { button });
      if (!down && !held) pointer("pointerup", { button });
      mouse(down ? "mousedown" : "mouseup", { button });
      if (click && !down && button === 0) mouse("click", { button });
    }
  };
  const receive = (m: NativeMouse) => {
    if (m.key) {
      const key = { bubbles: true, cancelable: true, code: m.key, key: m.key };
      el.dispatchEvent(new KeyboardEvent(m.down ? "keydown" : "keyup", key));
      return;
    }
    shiftKey = !!m.shift;
    if (m.dx || m.dy) {
      const by = { movementX: m.dx ?? 0, movementY: m.dy ?? 0 };
      pointer("pointermove", by);
      mouse("mousemove", by);
    }
    if (m.b !== undefined) setButtons(m.b, true);
  };
  w.PS4UploadMouse.setActive(true);
  w.__ps4uMouse = receive;
  return () => {
    // What is held is let go, but is no click: a click on the picture would capture again.
    setButtons(0, false);
    delete w.__ps4uMouse;
    w.PS4UploadMouse?.setActive(false);
  };
}
