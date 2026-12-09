import { useEffect } from "react";

/**
 * Holds the page behind an open dialog still. The app's scroll area is the shell's `<main>`
 * (marked `data-scroll-root`), not the body, so a wheel or swipe over a dialog's backdrop would
 * otherwise scroll the screen under it.
 *
 * Counted per element, so a confirm opened from inside another dialog doesn't let the page
 * scroll again when it closes first: the overflow is put back only when the last lock goes.
 */
type Lockable = { style: { overflow: string } };
const locks = new Map<Lockable, { count: number; previous: string }>();

/** Lock `root` for one overlay; the returned function releases that same root (once). */
export function lockScrollRoot(root: Lockable): () => void {
  const held = locks.get(root);
  if (held) {
    held.count += 1;
  } else {
    locks.set(root, { count: 1, previous: root.style.overflow });
    root.style.overflow = "hidden";
  }
  let released = false;
  return () => {
    if (released) return;
    released = true;
    const l = locks.get(root);
    if (!l) return;
    l.count -= 1;
    if (l.count <= 0) {
      locks.delete(root);
      root.style.overflow = l.previous;
    }
  };
}

/** For tests. */
export function activeScrollLocks(): number {
  let n = 0;
  for (const l of locks.values()) n += l.count;
  return n;
}

/** Locks every scroll root on the page while `active`. Does nothing where there is none (a test,
 *  a screen outside the shell). */
export function useScrollLock(active = true): void {
  useEffect(() => {
    if (!active || typeof document === "undefined") return;
    const roots = Array.from(document.querySelectorAll<HTMLElement>("[data-scroll-root]"));
    const releases = roots.map(lockScrollRoot);
    return () => releases.forEach((release) => release());
  }, [active]);
}
