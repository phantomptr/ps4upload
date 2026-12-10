import { useEffect, useRef, type ReactNode } from "react";

/** The stream bar's PS button: down while a finger, the mouse or Enter / Space holds it, so a tap
 *  is a short press and holding it is a long one. Its presses are the PS4's only: never a click on
 *  the picture, never the game's ✕ from Enter. */
export function PsButton({
  onPress,
  label,
  className,
  testId,
  children,
}: {
  /** Hold the PS button down (true) or let it go (the stream's setPs). */
  onPress: (down: boolean) => void;
  /** Its name and what it does (title and screen reader). */
  label: string;
  className: string;
  testId: string;
  children: ReactNode;
}) {
  const held = useRef(false);
  const pressRef = useRef(onPress);
  useEffect(() => {
    pressRef.current = onPress;
  }, [onPress]);
  const press = (down: boolean) => {
    if (held.current === down) return;
    held.current = down;
    pressRef.current(down);
  };
  // Gone while held (the stream stopped): let go.
  useEffect(
    () => () => {
      if (!held.current) return;
      held.current = false;
      pressRef.current(false);
    },
    [],
  );
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      data-testid={testId}
      className={`touch-none select-none ${className}`}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.stopPropagation();
        try {
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        } catch {
          // Without capture it still sees its own pointerup.
        }
        press(true);
      }}
      onPointerUp={(e) => {
        e.stopPropagation();
        press(false);
      }}
      onPointerCancel={() => press(false)}
      onLostPointerCapture={() => press(false)}
      onKeyDown={(e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) press(true);
      }}
      onKeyUp={(e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        e.stopPropagation();
        press(false);
      }}
      onBlur={() => press(false)}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onContextMenu={(e) => e.preventDefault()}
    >
      {children}
    </button>
  );
}
