import { useTr } from "../state/lang";

/** "Skip to main content": the first thing Tab reaches. Hidden until focused (`.skip-link` in
 *  index.css); Enter moves focus to the shell's `<main id="main">`, past the sidebar. */
export function SkipNav() {
  const tr = useTr();
  return (
    <a
      href="#main"
      className="skip-link"
      onClick={(e) => {
        // The router lives after the "#", so the link must not change the hash: move focus instead.
        e.preventDefault();
        document.getElementById("main")?.focus();
      }}
    >
      {tr("skip_to_main")}
    </a>
  );
}
