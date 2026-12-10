// The on-screen controller for phones and tablets: drawn over the picture, it sends the same pad
// as a controller (lib/rpStream.ts setScreenPad). Not tried on a PS4 yet.

import { useEffect, useRef, useState } from "react";
import { IDLE_PAD, PadButton, type PadState } from "../lib/rpPad";
import { TOUCH_H, TOUCH_W } from "../lib/rpTouch";
import { controllerScale, stickDoubleTap, thumbOffset, touchOpacity, type TouchSize } from "../lib/touchLook";
import type { ControllerPrefs } from "../lib/rpControllerPrefs";
import { useTr } from "../state/lang";

/** True when the on-screen controller should show: set on, or (auto) a touch screen with no
 *  controller connected. A controller connecting hides it. */
export function useTouchFirst(mode: ControllerPrefs["touchControls"]): boolean {
  const coarse = () => typeof window !== "undefined" && !!window.matchMedia?.("(pointer: coarse)").matches;
  const padConnected = () =>
    typeof navigator !== "undefined" &&
    typeof navigator.getGamepads === "function" &&
    Array.from(navigator.getGamepads()).some((g) => !!g?.connected);
  const [state, setState] = useState(() => ({ coarse: coarse(), pad: padConnected() }));
  useEffect(() => {
    const update = () => setState({ coarse: coarse(), pad: padConnected() });
    window.addEventListener("gamepadconnected", update);
    window.addEventListener("gamepaddisconnected", update);
    return () => {
      window.removeEventListener("gamepadconnected", update);
      window.removeEventListener("gamepaddisconnected", update);
    };
  }, []);
  if (mode === "on") return true;
  if (mode === "off") return false;
  return state.coarse && !state.pad;
}

type Part =
  | { kind: "button"; bit: number }
  | { kind: "trigger"; which: "l2" | "r2" }
  /** `click`: a double tap, holding the stick pressed in (L3/R3) while the finger stays. */
  | { kind: "stick"; which: "l" | "r"; cx: number; cy: number; radius: number; click?: boolean; at: number }
  /** `pressed`: the finger is a press of the touch pad (its button), until it slides away. */
  | { kind: "touchpad"; rect: DOMRect; x0: number; y0: number; pressed: boolean };

const STICK_RANGE = 32767;
/** How far (CSS px) a finger on the touch pad moves before it is a swipe, not a press. */
const TOUCHPAD_SLIDE = 12;

/** A finger at (x, y) on the drawn touch pad, as the PS4's touch pad point. */
function padPoint(x: number, y: number, rect: DOMRect): [number, number] {
  const fx = Math.min(1, Math.max(0, (x - rect.left) / (rect.width || 1)));
  const fy = Math.min(1, Math.max(0, (y - rect.top) / (rect.height || 1)));
  return [Math.round(fx * (TOUCH_W - 1)), Math.round(fy * (TOUCH_H - 1))];
}

/** A controller drawn over the picture: two sticks, D-pad, face buttons, shoulders, Options,
 *  Share, PS and a touch pad strip. Several fingers at once; each press buzzes the phone. Drawn
 *  as thin light outlines with a faint fill, so the game shows through; a press fills. */
export function TouchControls({
  send,
  opacity = 1,
  size = "m",
}: {
  /** Where the pad goes (the stream's setScreenPad). */
  send: (p: PadState) => void;
  opacity?: number;
  size?: TouchSize;
}) {
  const tr = useTr();
  const fingers = useRef(new Map<number, Part>());
  const pad = useRef<PadState>({ ...IDLE_PAD });
  const [view, setView] = useState<PadState>({ ...IDLE_PAD });
  const [held, setHeld] = useState({ l: false, r: false, touchpad: false });
  const lastStick = useRef({
    l: { down: null as number | null, up: null as number | null },
    r: { down: null as number | null, up: null as number | null },
  });
  const root = useRef<HTMLDivElement>(null);
  const [space, setSpace] = useState({ width: 0, height: 0 });
  const sendRef = useRef(send);
  useEffect(() => {
    sendRef.current = send;
  }, [send]);
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const measure = () => {
      const r = el.getBoundingClientRect();
      setSpace((s) => (s.width === r.width && s.height === r.height ? s : { width: r.width, height: r.height }));
    };
    measure();
    if (typeof ResizeObserver === "undefined") {
      window.addEventListener("resize", measure);
      return () => window.removeEventListener("resize", measure);
    }
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  // Gone (hidden, the stream ended): nothing stays held.
  useEffect(() => () => sendRef.current({ ...IDLE_PAD }), []);

  const apply = () => {
    const p: PadState = { ...IDLE_PAD, touch: null };
    const on = { l: false, r: false, touchpad: false };
    for (const part of fingers.current.values()) {
      if (part.kind === "stick") on[part.which] = true;
      if (part.kind === "stick" && part.click) p.buttons |= part.which === "l" ? PadButton.L3 : PadButton.R3;
      if (part.kind === "touchpad") on.touchpad = true;
      if (part.kind === "button") p.buttons |= part.bit;
      if (part.kind === "trigger") p[part.which] = 255;
      if (part.kind === "touchpad" && part.pressed) p.buttons |= PadButton.TOUCHPAD;
    }
    p.lx = pad.current.lx;
    p.ly = pad.current.ly;
    p.rx = pad.current.rx;
    p.ry = pad.current.ry;
    p.touch = pad.current.touch ?? null;
    sendRef.current(p);
    setView(p);
    setHeld((h) => (h.l === on.l && h.r === on.r && h.touchpad === on.touchpad ? h : on));
  };

  const moveStick = (part: Extract<Part, { kind: "stick" }>, x: number, y: number) => {
    const dx = Math.max(-1, Math.min(1, (x - part.cx) / part.radius));
    const dy = Math.max(-1, Math.min(1, (y - part.cy) / part.radius));
    pad.current[part.which === "l" ? "lx" : "rx"] = Math.round(dx * STICK_RANGE);
    pad.current[part.which === "l" ? "ly" : "ry"] = Math.round(dy * STICK_RANGE);
  };

  const down = (e: React.PointerEvent, make: (el: HTMLElement) => Part) => {
    e.preventDefault();
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    try {
      // Keeps a finger that slides off the button on it.
      el.setPointerCapture(e.pointerId);
    } catch {
      // Without capture the button still sees its own pointerup and pointercancel.
    }
    const part = make(el);
    if (part.kind === "stick") {
      const last = lastStick.current[part.which];
      part.click = stickDoubleTap(last.down, last.up, e.timeStamp);
      last.down = e.timeStamp;
      last.up = null;
    }
    fingers.current.set(e.pointerId, part);
    if (part.kind === "stick") moveStick(part, e.clientX, e.clientY);
    if (part.kind === "touchpad") pad.current.touch = padPoint(e.clientX, e.clientY, part.rect);
    navigator.vibrate?.(8);
    apply();
  };
  const move = (e: React.PointerEvent) => {
    const part = fingers.current.get(e.pointerId);
    if (!part) return;
    e.stopPropagation();
    if (part.kind === "stick") moveStick(part, e.clientX, e.clientY);
    else if (part.kind === "touchpad") {
      pad.current.touch = padPoint(e.clientX, e.clientY, part.rect);
      if (part.pressed && Math.hypot(e.clientX - part.x0, e.clientY - part.y0) > TOUCHPAD_SLIDE) part.pressed = false;
    } else return;
    apply();
  };
  const up = (e: React.PointerEvent) => {
    const part = fingers.current.get(e.pointerId);
    if (!part) return;
    e.stopPropagation();
    fingers.current.delete(e.pointerId);
    if (part.kind === "stick") {
      // A double tap's own release does not start another one.
      lastStick.current[part.which] = part.click ? { down: null, up: null } : { down: part.at, up: e.timeStamp };
      pad.current[part.which === "l" ? "lx" : "rx"] = 0;
      pad.current[part.which === "l" ? "ly" : "ry"] = 0;
    }
    if (part.kind === "touchpad") pad.current.touch = null;
    apply();
  };
  // Taps on the controller are the controller's: never a click on the picture.
  const stop = (e: React.SyntheticEvent) => e.stopPropagation();
  const handlers = { onPointerMove: move, onPointerUp: up, onPointerCancel: up, onClick: stop, onDoubleClick: stop };

  const pressed = (bit: number) => (view.buttons & bit) !== 0;
  const line = (on: boolean) =>
    `border-[1.5px] shadow-[0_0_3px_rgba(0,0,0,0.35)] transition-colors duration-75 ${
      on ? "border-white bg-white/50" : "border-white/70 bg-white/10"
    }`;
  const glyph = "text-white [text-shadow:0_1px_2px_rgba(0,0,0,0.6)]";
  const svgShadow: React.CSSProperties = { filter: "drop-shadow(0 0 1.5px rgba(0,0,0,0.5))" };
  const stroke = (on: boolean) => ({
    stroke: on ? "#fff" : "rgba(255,255,255,0.75)",
    fill: on ? "rgba(255,255,255,0.5)" : "rgba(255,255,255,0.1)",
  });
  // Every key's hit area is at least 44 px across on the screen, however small it is drawn.
  const hit = "pointer-events-auto flex touch-none select-none items-center justify-center bg-transparent p-0";
  const hitSize: React.CSSProperties = { minHeight: "calc(44px / var(--k))", minWidth: "calc(44px / var(--k))" };

  const btn = (label: string, bit: number, cls: string, art: React.ReactNode) => (
    <button
      type="button"
      aria-label={label}
      onPointerDown={(e) => down(e, () => ({ kind: "button", bit }))}
      {...handlers}
      className={`${hit} ${cls}`}
      style={hitSize}
    >
      {art}
    </button>
  );
  const tab = (label: string, on: boolean, side: "l" | "r", top: boolean) => (
    <span
      className={`flex h-[32px] w-[76px] items-center justify-center text-[13px] font-semibold tracking-wide ${glyph} ${line(on)}`}
      style={{ borderRadius: top ? (side === "l" ? "16px 9px 9px 9px" : "9px 16px 9px 9px") : "9px" }}
    >
      {label}
    </span>
  );
  const shoulder = (label: string, bit: number, side: "l" | "r") => btn(label, bit, "h-[44px] w-[84px]", tab(label, pressed(bit), side, false));
  const trig = (label: string, which: "l2" | "r2", side: "l" | "r") => (
    <button
      type="button"
      aria-label={label}
      onPointerDown={(e) => down(e, () => ({ kind: "trigger", which }))}
      {...handlers}
      className={`${hit} h-[44px] w-[84px]`}
      style={hitSize}
    >
      {tab(label, view[which] > 0, side, true)}
    </button>
  );
  const arrow = (label: string, bit: number, turn: number) =>
    btn(
      label,
      bit,
      "h-[52px] w-[52px]",
      <svg viewBox="0 0 52 52" width="52" height="52" aria-hidden style={svgShadow}>
        <g transform={`rotate(${turn} 26 26)`} strokeWidth="1.5" strokeLinejoin="round" {...stroke(pressed(bit))}>
          <path d="M10 9 Q10 3 16 3 L36 3 Q42 3 42 9 L42 30 Q42 34.5 38.5 38 L29.5 47 Q26 50.5 22.5 47 L13.5 38 Q10 34.5 10 30 Z" />
          <path d="M20.5 23 L26 17 L31.5 23" fill="none" stroke="#fff" strokeLinecap="round" strokeWidth="1.8" />
        </g>
      </svg>,
    );
  const face = (label: string, bit: number, shape: React.ReactNode) =>
    btn(
      label,
      bit,
      "h-[52px] w-[52px]",
      <svg viewBox="0 0 52 52" width="52" height="52" aria-hidden style={svgShadow}>
        <circle cx="26" cy="26" r="22.5" strokeWidth="1.5" {...stroke(pressed(bit))} />
        <g fill="none" stroke="#fff" strokeWidth="1.8" strokeLinejoin="round" strokeLinecap="round">
          {shape}
        </g>
      </svg>,
    );
  const pill = (label: string, bit: number) =>
    btn(
      label,
      bit,
      "h-[44px] min-w-[64px] px-[4px]",
      <span className={`flex h-[24px] items-center rounded-full px-[10px] text-[10px] font-semibold uppercase tracking-wider ${glyph} ${line(pressed(bit))}`}>
        {label}
      </span>,
    );
  const round = (label: string, bit: number) =>
    btn(
      label,
      bit,
      "h-[44px] w-[44px]",
      <span className={`flex h-[36px] w-[36px] items-center justify-center rounded-full text-[11px] font-bold ${glyph} ${line(pressed(bit))}`}>
        {label}
      </span>,
    );
  const stick = (which: "l" | "r") => {
    const { dx, dy } = thumbOffset(which === "l" ? view.lx : view.rx, which === "l" ? view.ly : view.ry, 34);
    const on = held[which];
    return (
      <div
        role="group"
        aria-label={which === "l" ? tr("rp_touch_left_stick") : tr("rp_touch_right_stick")}
        title={tr("rp_touch_stick_click", { button: which === "l" ? "L3" : "R3" })}
        onPointerDown={(e) =>
          down(e, (el) => {
            const r = el.getBoundingClientRect();
            return { kind: "stick", which, cx: r.left + r.width / 2, cy: r.top + r.height / 2, radius: r.width / 2, at: e.timeStamp };
          })
        }
        {...handlers}
        className={`pointer-events-auto relative h-[124px] w-[124px] touch-none rounded-full border-[1.5px] shadow-[0_0_3px_rgba(0,0,0,0.3)] transition-colors duration-75 ${
          on ? "border-white/80 bg-white/[0.12]" : "border-white/45 bg-white/[0.05]"
        }`}
        data-testid={`rp-touch-stick-${which}`}
      >
        <div
          className={`absolute left-1/2 top-1/2 h-[54px] w-[54px] rounded-full ${line(on)}`}
          style={{ transform: `translate(calc(-50% + ${dx}px), calc(-50% + ${dy}px))` }}
        />
        <span
          className={`pointer-events-none absolute bottom-[6px] left-1/2 -translate-x-1/2 text-[9px] font-semibold ${
            pressed(which === "l" ? PadButton.L3 : PadButton.R3) ? "text-white" : "text-white/45"
          }`}
        >
          {which === "l" ? "L3" : "R3"}
        </span>
      </div>
    );
  };

  const k = controllerScale(size, space.width, space.height, false);
  const u = (n: number) => `${n}px * var(--k)`;
  const L = "max(12px, env(safe-area-inset-left))";
  const R = "max(12px, env(safe-area-inset-right))";
  const B = "max(12px, env(safe-area-inset-bottom))";
  const T = "max(10px, env(safe-area-inset-top))";
  const plus = (base: string, n: number, least = 0) =>
    !n ? base : least ? `calc(${base} + max(${u(n)}, ${least}px))` : `calc(${base} + ${u(n)})`;
  const at = (origin: string, pos: React.CSSProperties): React.CSSProperties => ({
    position: "absolute",
    ...pos,
    transform: "scale(var(--k))",
    transformOrigin: origin,
  });
  const clusterPos = (side: "left" | "right"): React.CSSProperties => ({ top: "58%", translate: "0 -50%", [side]: side === "left" ? L : R });
  const stickPos = (side: "left" | "right"): React.CSSProperties => ({ bottom: plus(B, 0, 44), [side]: plus(side === "left" ? L : R, 168) });

  return (
    <div
      ref={root}
      className="pointer-events-none absolute inset-0 z-10 select-none [-webkit-touch-callout:none]"
      style={{ ["--k" as string]: k }}
      data-testid="rp-touch"
      data-scale={k}
      onContextMenu={(e) => e.preventDefault()}
    >
      <div className="absolute inset-0" style={{ opacity: touchOpacity(opacity) }}>
        <div style={at("top left", { top: T, left: L })}>
          <div className="ms-[8px] flex flex-col" style={{ rotate: "6deg", transformOrigin: "top left" }}>
            {trig("L2", "l2", "l")}
            {shoulder("L1", PadButton.L1, "l")}
          </div>
        </div>
        <div style={at("top right", { top: T, right: R })}>
          <div className="me-[8px] flex flex-col items-end" style={{ rotate: "-6deg", transformOrigin: "top right" }}>
            {trig("R2", "r2", "r")}
            {shoulder("R1", PadButton.R1, "r")}
          </div>
        </div>
        <div
          role="group"
          aria-label={tr("rp_touch_touchpad")}
          onPointerDown={(e) => down(e, (el) => ({ kind: "touchpad", rect: el.getBoundingClientRect(), x0: e.clientX, y0: e.clientY, pressed: true }))}
          {...handlers}
          className={`pointer-events-auto absolute touch-none rounded-2xl border-[1.5px] shadow-[0_0_3px_rgba(0,0,0,0.3)] transition-colors duration-75 ${
            held.touchpad ? "border-white/80 bg-white/25" : "border-white/40 bg-white/[0.05]"
          }`}
          style={{ top: T, left: "50%", translate: "-50% 0", width: `min(calc(${u(250)}), 34vw)`, height: `max(44px, calc(${u(56)}))` }}
          data-testid="rp-touch-touchpad"
        />
        <div className="grid grid-cols-3 grid-rows-3" style={at("left center", clusterPos("left"))}>
          <span />
          {arrow("↑", PadButton.UP, 0)}
          <span />
          {arrow("←", PadButton.LEFT, -90)}
          <span />
          {arrow("→", PadButton.RIGHT, 90)}
          <span />
          {arrow("↓", PadButton.DOWN, 180)}
          <span />
        </div>
        <div className="grid grid-cols-3 grid-rows-3" style={at("right center", clusterPos("right"))}>
          <span />
          {face("△", PadButton.TRIANGLE, <path d="M26 16.5 L35 32 L17 32 Z" />)}
          <span />
          {face("□", PadButton.SQUARE, <rect x="18" y="18" width="16" height="16" rx="1" />)}
          <span />
          {face("○", PadButton.CIRCLE, <circle cx="26" cy="26" r="8.5" />)}
          <span />
          {face("✕", PadButton.CROSS, <path d="M19 19 L33 33 M33 19 L19 33" />)}
          <span />
        </div>
        <div style={at("bottom left", stickPos("left"))}>{stick("l")}</div>
        <div style={at("bottom right", stickPos("right"))}>{stick("r")}</div>
        <div style={at("bottom left", { bottom: B, left: L })}>{pill("Share", PadButton.SHARE)}</div>
        <div style={at("bottom right", { bottom: B, right: R })}>{pill("Options", PadButton.OPTIONS)}</div>
        <div style={at("bottom center", { bottom: plus(B, 0, 48), left: "50%", translate: "-50% 0" })}>
          <div className="relative">
            {round("PS", PadButton.PS)}
            {pressed(PadButton.PS) && (
              <span
                className="pointer-events-none absolute bottom-full left-1/2 mb-1 w-max -translate-x-1/2 rounded-full bg-black/70 px-2 py-0.5 text-[10px] text-white"
                data-testid="rp-touch-ps-held"
              >
                {tr("rp_ps_held")}
              </span>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
