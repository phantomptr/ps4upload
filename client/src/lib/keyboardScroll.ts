/** When a phone's keyboard opens, the field being typed in moves to where it can be seen. */
export function installKeyboardScroll(w: Window = window): void {
  const vv = w.visualViewport;
  if (!vv) return;
  vv.addEventListener("resize", () => {
    const el = w.document.activeElement;
    if (!(el instanceof HTMLElement)) return;
    if (el.tagName !== "INPUT" && el.tagName !== "TEXTAREA" && !el.isContentEditable) return;
    if (el.getBoundingClientRect().bottom > vv.height + vv.offsetTop) {
      el.scrollIntoView({ block: "center", behavior: "smooth" });
    }
  });
}
