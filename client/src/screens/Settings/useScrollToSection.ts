import { useEffect, useRef, type RefObject } from "react";

/** How long the section is kept in place while the ones above it load. */
const SETTLE_MS = 2000;

/** Scrolls to `settings-<anchor>` inside `root` once per visit (`visit` is the address's key), and
 *  keeps it there while the sections above it load, until the person does something. */
export function useScrollToSection(root: RefObject<HTMLElement | null>, anchor: string | null, visit: string): void {
  const done = useRef("");
  useEffect(() => {
    const box = root.current;
    if (!anchor || !box || done.current === visit) return;
    const target = [...box.querySelectorAll("[id]")].find((e) => e.id === `settings-${anchor}`);
    if (!target) return;
    const go = () => target.scrollIntoView({ block: "start" });
    go();
    const watch = typeof ResizeObserver === "function" ? new ResizeObserver(go) : null;
    watch?.observe(box);
    const events = ["wheel", "touchstart", "pointerdown", "keydown"];
    const stop = () => {
      done.current = visit;
      watch?.disconnect();
      clearTimeout(timer);
      for (const e of events) window.removeEventListener(e, stop, true);
    };
    const timer = setTimeout(stop, SETTLE_MS);
    for (const e of events) window.addEventListener(e, stop, { capture: true, passive: true });
    return () => {
      watch?.disconnect();
      clearTimeout(timer);
      for (const e of events) window.removeEventListener(e, stop, true);
    };
  }, [root, anchor, visit]);
}
