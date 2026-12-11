import { useEffect, useRef } from "react";

/**
 * Runs `fn` when `value` changes while the component lives: not on the first render, and not when
 * a hidden screen is shown again.
 *
 * A screen behind another one (or behind another PS4) stays mounted in a hidden <Activity>
 * (layout/KeptScreens), which runs every effect again when it comes back. A plain effect that
 * fills a field from what is saved therefore also ran on the return, and threw away what was
 * being typed there.
 */
export function useOnChange<T>(value: T, fn: () => void): void {
  const last = useRef(value);
  useEffect(() => {
    if (Object.is(last.current, value)) return;
    last.current = value;
    fn();
  });
}
