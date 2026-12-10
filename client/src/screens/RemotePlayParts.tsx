// Parts of the Remote Play screen: the passcode and keyboard boxes shown over the picture, the
// controller setup (dead zone, button map, the mouse as the touch pad) and the recent pairing
// tries. Not tried on a PS4 yet.

import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { rpPairAttempts, type RpPairAttempt } from "../api/remotePlay";
import { Button } from "../components/Button";
import { RpMotionSetup } from "../components/RpMotionSetup";
import { Toggle } from "../components/Toggle";
import { PAD_CONTROLS, setMapping, type ButtonMap, type PadControl } from "../lib/rpButtonMap";
import { saveControllerPrefs, type ControllerPrefs } from "../lib/rpControllerPrefs";
import { KeyboardTyper } from "../lib/rpKeyboard";
import { IDLE_PAD, MAX_STICK_DEADZONE, padFromGamepads, type GamepadLike } from "../lib/rpPad";
import { useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm text-[var(--color-text)] placeholder:text-[var(--color-muted)]";

/** A control's name for the user: a symbol that needs no words, or a translated one. */
const CONTROL_KEYS: Partial<Record<PadControl, string>> = {
  up: "rp_btn_up",
  down: "rp_btn_down",
  left: "rp_btn_left",
  right: "rp_btn_right",
  touchpad: "rp_btn_touchpad",
  ps: "rp_btn_ps",
};

function useControlName() {
  const tr = useTr();
  return useCallback(
    (id: PadControl): string => {
      const key = CONTROL_KEYS[id];
      if (key) return tr(key);
      return PAD_CONTROLS.find((c) => c.id === id)?.label ?? id;
    },
    [tr],
  );
}

/** Remote Play's state could not be read: why, and a Retry, so the screen is never stuck on the
 *  error alone. */
export function StatusFailed({ error, retrying, onRetry }: { error: string; retrying: boolean; onRetry: () => void }) {
  const tr = useTr();
  return (
    <div className="flex flex-col items-start gap-3">
      <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
        {error}
      </p>
      <Button onClick={onRetry} disabled={retrying}>
        {tr("retry")}
      </Button>
    </div>
  );
}

/** The PS4 asks for the user's sign-in passcode before it starts the session. */
export function PasscodeBox({
  retry,
  onSend,
  onCancel,
}: {
  retry: boolean;
  onSend: (digits: string) => void;
  onCancel: () => void;
}) {
  const tr = useTr();
  const [digits, setDigits] = useState("");
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  const ok = /^\d{4}$/.test(digits);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!ok) return;
    onSend(digits);
    setDigits("");
  };
  return (
    <form
      role="dialog"
      aria-label={tr("rp_passcode_title")}
      data-testid="rp-passcode"
      onSubmit={submit}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") onCancel();
      }}
      className="surface-panel flex w-full max-w-sm flex-col gap-3 p-4 text-[var(--color-text)]"
    >
      <h2 className="text-base font-semibold">{tr("rp_passcode_title")}</h2>
      <p className="text-sm text-[var(--color-muted)]">{tr("rp_passcode_body")}</p>
      {retry && (
        <p role="alert" className="text-sm text-[var(--color-bad)]">
          {tr("rp_passcode_retry")}
        </p>
      )}
      <label className="flex flex-col gap-1 text-sm">
        <span>{tr("rp_passcode_label")}</span>
        <input
          ref={input}
          className={`${fieldClass} w-32 font-mono tracking-[0.5em]`}
          type="password"
          inputMode="numeric"
          autoComplete="off"
          maxLength={4}
          value={digits}
          onChange={(e) => setDigits(e.target.value.replace(/\D/g, "").slice(0, 4))}
          dir="ltr"
        />
      </label>
      <div className="flex flex-wrap gap-2">
        <Button type="submit" variant="primary" disabled={!ok}>
          {tr("rp_passcode_send")}
        </Button>
        <Button variant="ghost" onClick={onCancel}>
          {tr("rp_passcode_cancel")}
        </Button>
      </div>
    </form>
  );
}

/** The PS4's on-screen keyboard is open: type here, Enter keeps the text, Esc cancels. */
export function KeyboardBox({
  text,
  onText,
  onDone,
}: {
  text: string;
  onText: (text: string) => void;
  onDone: (accept: boolean) => void;
}) {
  const tr = useTr();
  const [value, setValue] = useState(text);
  const input = useRef<HTMLInputElement>(null);
  // One typer for the box's life (the box opens afresh each time the PS4's keyboard does): the
  // text goes out a short while after the last key.
  const [typer] = useState(() => new KeyboardTyper(onText, text));
  useEffect(() => {
    input.current?.focus();
    return () => typer.cancel();
  }, [typer]);
  const finish = (accept: boolean) => {
    if (accept) typer.flush();
    else typer.cancel();
    onDone(accept);
  };
  return (
    <div
      role="dialog"
      aria-label={tr("rp_keyboard_title")}
      data-testid="rp-keyboard"
      className="surface-panel flex w-full max-w-lg flex-col gap-2 p-3 text-[var(--color-text)]"
      onKeyDown={(e) => e.stopPropagation()}
    >
      <label className="flex flex-col gap-1 text-sm">
        <span className="font-semibold">{tr("rp_keyboard_title")}</span>
        <input
          ref={input}
          className={fieldClass}
          value={value}
          onChange={(e) => {
            setValue(e.target.value);
            typer.type(e.target.value);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              finish(true);
            } else if (e.key === "Escape") {
              e.preventDefault();
              finish(false);
            }
          }}
        />
      </label>
      <p className="text-xs text-[var(--color-muted)]">{tr("rp_keyboard_hint")}</p>
      <div className="flex gap-2">
        <Button variant="primary" onClick={() => finish(true)}>
          {tr("rp_keyboard_done")}
        </Button>
        <Button variant="ghost" onClick={() => finish(false)}>
          {tr("rp_keyboard_cancel")}
        </Button>
      </div>
    </div>
  );
}

interface PadInfo {
  id: string;
  standard: boolean;
}

function connectedPads(): PadInfo[] {
  if (typeof navigator === "undefined" || typeof navigator.getGamepads !== "function") return [];
  return Array.from(navigator.getGamepads())
    .filter((g): g is Gamepad => !!g?.connected)
    .map((g) => ({ id: g.id, standard: g.mapping === "standard" }));
}

/** The buttons a pad state holds, by name (for the live test line). */
export function heldNames(buttons: number, l2: number, r2: number, name: (id: PadControl) => string): string[] {
  const out: string[] = [];
  for (const c of PAD_CONTROLS) {
    if (c.bit !== null && buttons & c.bit) out.push(name(c.id));
    if (c.id === "l2" && l2 > 128) out.push(name("l2"));
    if (c.id === "r2" && r2 > 128) out.push(name("r2"));
  }
  return out;
}

/** The controller setup: what is connected and pressed now, the sticks' dead zone, the button
 *  map, and the mouse as the touch pad. Saved on this computer at each change. */
export function ControllerSetup({ prefs, onChange }: { prefs: ControllerPrefs; onChange: (p: ControllerPrefs) => void }) {
  const tr = useTr();
  const name = useControlName();
  const [pads, setPads] = useState<PadInfo[]>(connectedPads);
  const [held, setHeld] = useState<string[]>([]);
  useEffect(() => {
    const t = window.setInterval(() => {
      setPads(connectedPads());
      const list = typeof navigator.getGamepads === "function" ? Array.from(navigator.getGamepads()) : [];
      const p = list.length ? padFromGamepads(list as ReadonlyArray<GamepadLike | null>, prefs.deadzone) : IDLE_PAD;
      setHeld(heldNames(p.buttons, p.l2, p.r2, name));
    }, 150);
    return () => window.clearInterval(t);
  }, [prefs.deadzone, name]);
  const change = (p: ControllerPrefs) => {
    saveControllerPrefs(p);
    onChange(p);
  };
  const map: ButtonMap = prefs.buttonMap;
  return (
    <div className="surface-panel flex flex-col gap-4 p-4 text-sm" data-testid="rp-controller-setup">
      <div>
        <h3 className="text-base font-semibold">{tr("rp_ctrl_title")}</h3>
        <p className="text-[var(--color-muted)]">{tr("rp_ctrl_intro")}</p>
      </div>
      {pads.length === 0 ? (
        <p>{tr("rp_ctrl_none")}</p>
      ) : (
        <ul className="flex flex-col gap-1">
          {pads.map((p, i) => (
            <li key={`${p.id}-${i}`}>
              {tr("rp_ctrl_found", { name: p.id })}
              {!p.standard && <span className="block text-xs text-[var(--color-warn)]">{tr("rp_ctrl_nonstandard")}</span>}
            </li>
          ))}
        </ul>
      )}
      <p aria-live="polite">{tr("rp_ctrl_test", { buttons: held.length ? held.join(", ") : tr("rp_ctrl_pressed_none") })}</p>
      <label className="flex max-w-sm flex-col gap-1">
        <span>{tr("rp_ctrl_deadzone", { percent: Math.round(prefs.deadzone * 100) })}</span>
        <input
          type="range"
          min={0}
          max={MAX_STICK_DEADZONE}
          step={0.01}
          value={prefs.deadzone}
          onChange={(e) => change({ ...prefs, deadzone: Number(e.target.value) })}
        />
        <span className="text-xs text-[var(--color-muted)]">{tr("rp_ctrl_deadzone_hint")}</span>
      </label>
      <Toggle
        checked={prefs.mouseTouchpad}
        onChange={(on) => change({ ...prefs, mouseTouchpad: on, mouseAim: on ? false : prefs.mouseAim })}
        label={tr("rp_ctrl_mouse_touchpad")}
        hint={tr("rp_ctrl_mouse_touchpad_hint")}
        testId="rp-mouse-touchpad"
      />
      <Toggle
        checked={prefs.mouseAim}
        onChange={(on) => change({ ...prefs, mouseAim: on, mouseTouchpad: on ? false : prefs.mouseTouchpad })}
        label={tr("rp_ctrl_mouse_aim")}
        hint={tr("rp_ctrl_mouse_aim_hint")}
        testId="rp-mouse-aim"
      />
      {prefs.mouseAim && (
        <label className="flex max-w-xs flex-col gap-1 text-xs font-medium">
          <span className="flex justify-between">
            {tr("rp_ctrl_mouse_speed")}
            <span className="font-mono text-[var(--color-muted)]">{prefs.mouseSensitivity.toFixed(1)}×</span>
          </span>
          <input
            type="range"
            min={0.2}
            max={3}
            step={0.1}
            value={prefs.mouseSensitivity}
            onChange={(e) => change({ ...prefs, mouseSensitivity: Number(e.target.value) })}
            className="accent-[var(--color-accent)]"
          />
        </label>
      )}
      <RpMotionSetup prefs={prefs} onChange={change} />
      <div className="flex flex-col gap-2">
        <div>
          <h4 className="font-semibold">{tr("rp_ctrl_remap")}</h4>
          <p className="text-xs text-[var(--color-muted)]">{tr("rp_ctrl_remap_hint")}</p>
        </div>
        <div className="grid grid-cols-[auto_1fr] items-center gap-x-4 gap-y-1 sm:grid-cols-[auto_1fr_auto_1fr]">
          {PAD_CONTROLS.map((c) => (
            <label key={c.id} className="contents">
              <span>{name(c.id)}</span>
              <select
                className={fieldClass}
                value={map[c.id] ?? c.id}
                onChange={(e) => change({ ...prefs, buttonMap: setMapping(map, c.id, e.target.value as PadControl | "none") })}
              >
                {PAD_CONTROLS.map((t) => (
                  <option key={t.id} value={t.id}>
                    {name(t.id)}
                  </option>
                ))}
                <option value="none">{tr("rp_ctrl_send_none")}</option>
              </select>
            </label>
          ))}
        </div>
        <div>
          <Button variant="ghost" onClick={() => change({ ...prefs, buttonMap: {} })} disabled={Object.keys(map).length === 0}>
            {tr("rp_ctrl_reset")}
          </Button>
        </div>
      </div>
    </div>
  );
}

/** The last pairing tries since the engine started (never a PIN or a key). */
export function PairAttempts({ addr, refresh }: { addr: string; refresh: number }) {
  const tr = useTr();
  const [list, setList] = useState<RpPairAttempt[]>([]);
  useEffect(() => {
    let live = true;
    rpPairAttempts()
      .then((a) => {
        if (live) setList(a.filter((x) => x.addr === addr));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [addr, refresh]);
  if (list.length === 0) return null;
  return (
    <div className="text-sm" data-testid="rp-pair-attempts">
      <h3 className="mb-1 font-semibold">{tr("rp_attempts_title")}</h3>
      <ul className="flex flex-col gap-0.5">
        {list
          .slice()
          .reverse()
          .map((a, i) => (
            <li key={`${a.atMs}-${i}`} className={a.ok ? "text-[var(--color-good)]" : "text-[var(--color-muted)]"}>
              <time dateTime={new Date(a.atMs).toISOString()}>{formatDate(a.atMs, "time")}</time>
              {" · "}
              {a.ok ? tr("rp_attempt_ok") : tr("rp_attempt_failed")}
              {!a.ok && a.reason && ` (${tr(`rp_attempt_${a.reason}`)})`}
              {a.code && (
                <span className="font-mono text-xs" dir="ltr">
                  {" "}
                  {a.code}
                </span>
              )}
            </li>
          ))}
      </ul>
    </div>
  );
}

