/**
 * A phone's on-screen keyboard shrinks the visible part of the page: the box being typed in is
 * brought back into view when the keyboard covers it.
 */
export function installKeyboardScroll(w: Window = window): () => void {
  const vv = w.visualViewport;
  if (!vv) return () => undefined;
  const onResize = () => {
    const el = w.document.activeElement as HTMLElement | null;
    if (!el || !(el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable)) return;
    if (el.getBoundingClientRect().bottom > vv.height + vv.offsetTop) el.scrollIntoView({ block: "center", behavior: "smooth" });
  };
  vv.addEventListener("resize", onResize);
  return () => vv.removeEventListener("resize", onResize);
}
