// Play's settings in one drawer over the stream: a panel at the right edge, or a sheet from the
// bottom on a phone. Picture (quality, how the picture fills its box, brightness, contrast and
// colour), Sound (volume, the microphone) and Controls (the controller setup, the mouse, the
// keys). While it is open the PS4 gets an idle pad, so arrows and typing work in the settings.

import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { X } from "lucide-react";
import { Button } from "../components/Button";
import { readingKey } from "../components/Tabs";
import { Toggle } from "../components/Toggle";
import { androidPipAvailable, setAndroidPipWanted, useAndroidPip } from "../lib/androidPip";
import { activateFocusTrap } from "../lib/focusTrap";
import { saveControllerPrefs, type ControllerPrefs } from "../lib/rpControllerPrefs";
import type { TouchSize } from "../lib/touchLook";
import { canUseMic } from "../lib/rpMic";
import type { KeyAction } from "../lib/rpPad";
import { DEFAULT_PICTURE, type Fit, type PictureSettings } from "../lib/rpPicture";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useTr } from "../state/lang";
import { useRpLive } from "../state/rpLive";
import { KeyRemap } from "./KeyRemap";
import { ControllerSetup } from "./RemotePlayParts";

export type SettingsTab = "picture" | "sound" | "controls";
const TABS: SettingsTab[] = ["picture", "sound", "controls"];
/** The tab Settings opens on: the one last looked at, on this device. */
const TAB_KEY = "ps4upload.rp.settings_tab.v1";
/** A drag down this far (px) on the phone sheet's top closes it. */
const SWIPE_CLOSE_PX = 72;

/** Marks the buttons that open and close Settings: a press on one is theirs (it toggles), not a
 *  press outside the drawer. */
export const SETTINGS_OPENER = { "data-rp-settings-opener": "" };

export const QUALITIES = [
  { id: "720_30", q: { height: 720, fps: 30 }, label: "rp_q_720_30" },
  { id: "720_60", q: { height: 720, fps: 60 }, label: "rp_q_720_60" },
  { id: "1080_60", q: { height: 1080, fps: 60 }, label: "rp_q_1080_60" },
] as const;

const selectClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm text-[var(--color-text)]";

function savedTab(): SettingsTab {
  const v = safeGetItem(TAB_KEY);
  return TABS.includes(v as SettingsTab) ? (v as SettingsTab) : "picture";
}

/** Phones get the sheet from the bottom; wider screens the panel at the side. */
function useNarrow(): boolean {
  const query = "(max-width: 639px)";
  const [narrow, setNarrow] = useState(() => typeof window !== "undefined" && !!window.matchMedia?.(query).matches);
  useEffect(() => {
    const m = window.matchMedia?.(query);
    if (!m) return;
    const on = () => setNarrow(m.matches);
    m.addEventListener("change", on);
    return () => m.removeEventListener("change", on);
  }, []);
  return narrow;
}

/** The element in full screen (the picture), so the drawer opens inside it and never leaves full
 *  screen; null when nothing is. */
function useFullscreenElement(): Element | null {
  const [el, setEl] = useState<Element | null>(() => (typeof document !== "undefined" ? document.fullscreenElement : null));
  useEffect(() => {
    const on = () => setEl(document.fullscreenElement);
    document.addEventListener("fullscreenchange", on);
    return () => document.removeEventListener("fullscreenchange", on);
  }, []);
  return el;
}

/** Presses and keys inside the drawer are the drawer's, never the picture's. */
const keep = {
  onClick: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onPointerDown: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onPointerUp: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onPointerMove: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onContextMenu: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onKeyDown: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onKeyUp: (e: { stopPropagation(): void }) => e.stopPropagation(),
};

/** How long the stream may go on when no window shows it. */
export const KEEP_ALIVE_CHOICES = [
  { seconds: 60, key: "rp_keep_1m" },
  { seconds: 300, key: "rp_keep_5m" },
  { seconds: 600, key: "rp_keep_10m" },
];
export const KEEP_ALIVE_DEFAULT_S = 300;

/** What the drawer shows and changes. Everything is kept on this computer by its owner. */
export interface PlaySettingsValues {
  quality: string;
  onQuality: (id: string) => void;
  micWanted: boolean;
  onMicWanted: (on: boolean) => void;
  /** Seconds the stream goes on when no window shows it. */
  keepAlive: number;
  onKeepAlive: (s: number) => void;
  volume: number;
  onVolume: (v: number) => void;
  look: PictureSettings;
  onLook: (p: Partial<PictureSettings>) => void;
  prefs: ControllerPrefs;
  onPrefs: (p: ControllerPrefs) => void;
  keymap: Record<string, KeyAction>;
  /** null: back to the default keys. */
  onKeymap: (k: Record<string, KeyAction> | null) => void;
}

/**
 * Play's settings drawer. Esc, ✕, a press outside, the Settings button again and (on the sheet)
 * a swipe down close it; focus goes back to where it was.
 */
export function SettingsDrawer({
  open,
  onClose,
  running,
  values,
}: {
  open: boolean;
  onClose: () => void;
  /** A session is running: what applies only on the next start says so. */
  running: boolean;
  values: PlaySettingsValues;
}) {
  const tr = useTr();
  const idBase = useId();
  const narrow = useNarrow();
  const fullscreen = useFullscreenElement();
  const [tab, setTabState] = useState<SettingsTab>(savedTab);
  const panel = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState(0);
  const dragFrom = useRef<{ y: number; id: number; moved: boolean } | null>(null);
  const setTab = (t: SettingsTab) => {
    setTabState(t);
    safeSetItem(TAB_KEY, t);
  };
  const onCloseRef = useRef(onClose);
  useEffect(() => {
    onCloseRef.current = onClose;
  });

  useEffect(() => {
    if (!open) return;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    // A hidden pointer (mouse aim) could not reach the settings.
    if (document.pointerLockElement) void Promise.resolve(document.exitPointerLock?.()).catch(() => undefined);
    queueMicrotask(() => {
      const el = panel.current?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
      (el ?? panel.current)?.focus({ preventScroll: true });
    });
    const doc = {
      addEventListener: (t: "keydown", fn: (e: KeyboardEvent) => void) => document.addEventListener(t, fn, true),
      removeEventListener: (t: "keydown", fn: (e: KeyboardEvent) => void) => document.removeEventListener(t, fn, true),
    };
    const release = activateFocusTrap(() => panel.current, doc, {
      onEscape: (e) => {
        e.preventDefault();
        e.stopPropagation();
        onCloseRef.current();
      },
    });
    return () => {
      release();
      queueMicrotask(() => {
        if (opener?.isConnected && opener.getClientRects().length > 0) opener.focus({ preventScroll: true });
      });
    };
  }, [open]);

  // A press anywhere outside closes it (the buttons that toggle it excepted).
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      const t = e.target as Element | null;
      if (!t || panel.current?.contains(t) || t.closest?.("[data-rp-settings-opener]")) return;
      onCloseRef.current();
    };
    document.addEventListener("pointerdown", away, true);
    return () => document.removeEventListener("pointerdown", away, true);
  }, [open]);

  // The sheet follows a finger dragging its top down; far enough, it closes.
  const onDragDown = useCallback((e: React.PointerEvent) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    dragFrom.current = { y: e.clientY, id: e.pointerId, moved: false };
  }, []);
  const onDragMove = useCallback((e: React.PointerEvent) => {
    const d = dragFrom.current;
    if (!d || d.id !== e.pointerId) return;
    const dy = e.clientY - d.y;
    if (!d.moved) {
      if (dy < 8) return;
      d.moved = true;
      (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    }
    setDrag(Math.max(0, dy));
  }, []);
  const onDragEnd = useCallback((e: React.PointerEvent) => {
    const d = dragFrom.current;
    if (!d || d.id !== e.pointerId) return;
    dragFrom.current = null;
    setDrag(0);
    if (d.moved && e.clientY - d.y > SWIPE_CLOSE_PX) onCloseRef.current();
  }, []);

  if (!open) return null;

  const sheet = narrow;
  const contained = fullscreen !== null;
  const pos = contained ? "absolute" : "fixed";
  const labels: Record<SettingsTab, string> = {
    picture: tr("rp_set_picture"),
    sound: tr("rp_set_sound"),
    controls: tr("rp_set_controls"),
  };
  const onTabKey = (e: React.KeyboardEvent) => {
    const i = TABS.indexOf(tab);
    let next = -1;
    const key = readingKey(e.key);
    if (key === "ArrowRight") next = (i + 1) % TABS.length;
    else if (key === "ArrowLeft") next = (i - 1 + TABS.length) % TABS.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = TABS.length - 1;
    if (next < 0) return;
    e.preventDefault();
    setTab(TABS[next]);
    document.getElementById(`${idBase}-tab-${TABS[next]}`)?.focus();
  };
  const tabList = (
    <div
      role="tablist"
      aria-label={tr("rp_settings")}
      className={sheet ? "grid min-w-0 flex-1 grid-cols-3 gap-1" : "flex min-w-0 flex-1 gap-1.5"}
      onKeyDown={onTabKey}
    >
      {TABS.map((t) => (
        <button
          key={t}
          id={`${idBase}-tab-${t}`}
          type="button"
          role="tab"
          aria-selected={tab === t}
          aria-controls={`${idBase}-panel`}
          tabIndex={tab === t ? 0 : -1}
          onClick={() => setTab(t)}
          className={`chip min-h-8 whitespace-nowrap text-xs ${sheet ? "min-w-0 justify-center overflow-hidden px-1" : "shrink-0 px-3"}`}
          data-testid={`rp-settings-tab-${t}`}
        >
          <span className="truncate">{labels[t]}</span>
        </button>
      ))}
    </div>
  );
  const closeButton = (
    <button
      type="button"
      onClick={onClose}
      aria-label={tr("rp_settings_close")}
      title={tr("rp_settings_close")}
      className="grid h-9 w-9 shrink-0 place-items-center rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] text-[var(--color-muted)] hover:text-[var(--color-text)]"
      data-testid="rp-settings-close"
    >
      <X size={16} aria-hidden />
    </button>
  );
  const dragProps = sheet ? { onPointerDown: onDragDown, onPointerMove: onDragMove, onPointerUp: onDragEnd, onPointerCancel: onDragEnd } : {};

  const drawer = (
    <div
      ref={panel}
      role="dialog"
      aria-modal="true"
      aria-labelledby={`${idBase}-title`}
      tabIndex={-1}
      data-testid="rp-settings"
      data-layout={sheet ? "sheet" : "side"}
      className={`${pos} z-50 flex flex-col overflow-hidden text-[var(--color-text)] outline-none glass-float ${
        sheet
          ? `inset-x-0 bottom-0 mx-auto w-full max-w-xl rounded-t-[var(--radius-panel)] anim-sheet-up ${contained ? "" : "max-h-[85dvh]"}`
          : "right-2 w-[min(26rem,calc(100%-1rem))] rounded-[var(--radius-panel)] anim-side"
      }`}
      style={
        sheet
          ? {
              maxHeight: contained ? "85%" : undefined,
              paddingBottom: "env(safe-area-inset-bottom)",
              translate: drag ? `0 ${drag}px` : undefined,
              transition: drag ? "none" : "translate 160ms ease-out",
            }
          : {
              top: "max(0.5rem, env(safe-area-inset-top))",
              bottom: "max(0.5rem, env(safe-area-inset-bottom))",
              marginRight: "env(safe-area-inset-right)",
            }
      }
      {...keep}
    >
      <div className={sheet ? "touch-none" : undefined} {...dragProps}>
        {sheet && (
          <div className="flex justify-center pt-2" aria-hidden data-testid="rp-settings-grip">
            <span className="h-1 w-10 rounded-full bg-[var(--color-muted)] opacity-40" />
          </div>
        )}
        <div className={`flex items-center gap-3 px-5 pb-3 ${sheet ? "pt-1" : "pt-4"}`}>
          <h2 id={`${idBase}-title`} className={sheet ? "sr-only" : "min-w-0 flex-1 truncate text-base font-semibold"}>
            {tr("rp_settings")}
          </h2>
          {sheet && tabList}
          {closeButton}
        </div>
        {!sheet && <div className="px-5 pb-3">{tabList}</div>}
      </div>
      <div
        id={`${idBase}-panel`}
        role="tabpanel"
        aria-labelledby={`${idBase}-tab-${tab}`}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain border-t border-[var(--color-border)] px-5 pb-5 pt-4 text-sm"
      >
        {running && (
          <p className="mb-4 text-xs text-[var(--color-muted)]" data-testid="rp-settings-paused">
            {tr("rp_settings_paused")}
          </p>
        )}
        <SettingsBody tab={tab} running={running} values={values} />
      </div>
    </div>
  );
  return createPortal(drawer, fullscreen ?? document.body);
}

/** A group of settings in a tab, under its own small heading. */
function Section({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="space-y-3">
      {title && <h3 className="text-sm font-semibold">{title}</h3>}
      {children}
    </section>
  );
}

function Hint({ children }: { children: ReactNode }) {
  return <p className="text-xs text-[var(--color-muted)]">{children}</p>;
}

/** One tab of Play's settings. */
export function SettingsBody({ tab, running, values: v }: { tab: SettingsTab; running: boolean; values: PlaySettingsValues }) {
  const tr = useTr();
  if (tab === "picture") return <PictureTab running={running} v={v} />;
  if (tab === "sound") {
    return (
      <div className="space-y-6">
        <Section>
          <label className="flex flex-col gap-1 text-xs font-medium">
            <span className="flex justify-between">
              {tr("rp_volume")}
              <span className="font-mono text-[var(--color-muted)]">{Math.round(v.volume * 100)}%</span>
            </span>
            <input
              type="range"
              min={0}
              max={100}
              step={5}
              value={Math.round(v.volume * 100)}
              onChange={(e) => v.onVolume(Number(e.target.value) / 100)}
              className="accent-[var(--color-accent)]"
              data-testid="rp-volume"
            />
          </label>
        </Section>
        {canUseMic() && (
          <Section>
            <Toggle
              checked={v.micWanted}
              onChange={v.onMicWanted}
              disabled={running}
              label={tr("rp_mic_setting")}
              hint={tr("rp_mic_setting_hint")}
              testId="rp-mic-setting"
            />
          </Section>
        )}
      </div>
    );
  }
  return (
    <div className="space-y-6">
      <ControllerSetup prefs={v.prefs} onChange={v.onPrefs} />
      <TouchSetting prefs={v.prefs} onChange={v.onPrefs} />
      <Section title={tr("rp_keys")}>
        <Hint>{tr("rp_keys_intro")}</Hint>
        <KeyRemap keymap={v.keymap} onChange={v.onKeymap} />
      </Section>
    </div>
  );
}

/** The on-screen controller for phones and tablets: when it shows, how big and how solid. */
function TouchSetting({ prefs, onChange }: { prefs: ControllerPrefs; onChange: (p: ControllerPrefs) => void }) {
  const tr = useTr();
  const change = (p: Partial<ControllerPrefs>) => {
    const next = { ...prefs, ...p };
    saveControllerPrefs(next);
    onChange(next);
  };
  return (
    <Section title={tr("rp_touch_controls")}>
      <label className="flex flex-col gap-1 text-xs font-medium">
        <span>{tr("rp_touch_controls")}</span>
        <select
          className={selectClass}
          value={prefs.touchControls}
          onChange={(e) => change({ touchControls: e.target.value as ControllerPrefs["touchControls"] })}
          data-testid="rp-touch-controls"
        >
          <option value="auto">{tr("rp_touch_auto")}</option>
          <option value="on">{tr("rp_touch_on")}</option>
          <option value="off">{tr("rp_touch_off")}</option>
        </select>
      </label>
      {prefs.touchControls !== "off" && (
        <div className="grid grid-cols-2 items-end gap-3">
          <label className="flex flex-col gap-1 text-xs font-medium">
            <span>{tr("rp_touch_size")}</span>
            <select
              className={selectClass}
              value={prefs.touchSize}
              onChange={(e) => change({ touchSize: e.target.value as TouchSize })}
              data-testid="rp-touch-size"
            >
              <option value="s">{tr("rp_touch_size_s")}</option>
              <option value="m">{tr("rp_touch_size_m")}</option>
              <option value="l">{tr("rp_touch_size_l")}</option>
            </select>
          </label>
          <label className="flex flex-col gap-1 text-xs font-medium">
            {tr("rp_touch_opacity")}
            <input
              type="range"
              min={25}
              max={100}
              step={5}
              value={Math.round(prefs.touchOpacity * 100)}
              onChange={(e) => change({ touchOpacity: Number(e.target.value) / 100 })}
              className="h-10 accent-[var(--color-accent)]"
              data-testid="rp-touch-opacity"
            />
          </label>
        </div>
      )}
      <Hint>{tr("rp_touch_hint")}</Hint>
    </Section>
  );
}

/** Settings › Picture: the quality asked of the PS4 at start, then how the picture fills its box
 *  and its brightness, contrast and colour (these apply at once). */
function PictureTab({ running, v }: { running: boolean; v: PlaySettingsValues }) {
  const tr = useTr();
  const mini = useRpLive((s) => s.mini);
  const setMini = useRpLive((s) => s.setMini);
  const look = v.look;
  const floats = useAndroidPip((s) => s.wanted);
  const slider = (field: "brightness" | "contrast" | "saturation", label: string, min: number, max: number) => (
    <label className="flex flex-col gap-1 text-xs font-medium">
      <span className="flex justify-between">
        {label}
        <span className="font-mono text-[var(--color-muted)]">{look[field]}%</span>
      </span>
      <input
        type="range"
        min={min}
        max={max}
        step={5}
        value={look[field]}
        onChange={(e) => v.onLook({ [field]: Number(e.target.value) } as Partial<PictureSettings>)}
        className="accent-[var(--color-accent)]"
      />
    </label>
  );
  const fits: { id: Fit; key: string }[] = [
    { id: "fit", key: "rp_fit_fit" },
    { id: "fill", key: "rp_fit_fill" },
    { id: "stretch", key: "rp_fit_stretch" },
  ];
  return (
    <div className="space-y-6">
      <Section>
        <label className="flex flex-col gap-1 text-xs font-medium">
          <span>{tr("rp_quality")}</span>
          <select className={selectClass} value={v.quality} onChange={(e) => v.onQuality(e.target.value)} data-testid="rp-quality">
            {QUALITIES.map((x) => (
              <option key={x.id} value={x.id}>
                {tr(x.label)}
              </option>
            ))}
          </select>
        </label>
        {running && <Hint>{tr("rp_set_applies_next")}</Hint>}
        <Hint>{tr("rp_quality_note")}</Hint>
      </Section>
      <Section>
        <label className="flex flex-col gap-1 text-xs font-medium">
          <span>{tr("rp_keep_alive")}</span>
          <select
            className={selectClass}
            value={v.keepAlive}
            onChange={(e) => v.onKeepAlive(Number(e.target.value))}
            data-testid="rp-keep-alive"
          >
            {KEEP_ALIVE_CHOICES.map((c) => (
              <option key={c.seconds} value={c.seconds}>
                {tr(c.key)}
              </option>
            ))}
          </select>
        </label>
        {running && <Hint>{tr("rp_set_applies_next")}</Hint>}
      </Section>
      {androidPipAvailable() && (
        <Section>
          <Toggle
            checked={floats}
            onChange={setAndroidPipWanted}
            label={tr("rp_system_pip_setting")}
            hint={tr("rp_system_pip_setting_hint")}
          />
        </Section>
      )}
      <section className="flex flex-col gap-3" data-testid="rp-picture-panel">
        <div className="flex flex-col gap-1.5">
          <span className="text-xs font-medium">{tr("rp_fit")}</span>
          <div role="group" aria-label={tr("rp_fit")} className="flex flex-wrap gap-2">
            {fits.map((f) => (
              <button
                key={f.id}
                type="button"
                aria-pressed={look.fit === f.id}
                onClick={() => v.onLook({ fit: f.id })}
                className="chip min-h-8 px-3 text-xs"
              >
                {tr(f.key)}
              </button>
            ))}
          </div>
        </div>
        {slider("brightness", tr("rp_picture_brightness"), 50, 150)}
        {slider("contrast", tr("rp_picture_contrast"), 50, 150)}
        {slider("saturation", tr("rp_picture_saturation"), 0, 200)}
        <div>
          <Button variant="ghost" onClick={() => v.onLook({ ...DEFAULT_PICTURE })}>
            {tr("rp_picture_reset")}
          </Button>
        </div>
      </section>
      <Section>
        <Toggle checked={mini} onChange={setMini} label={tr("rp_mini_setting")} hint={tr("rp_mini_setting_hint")} />
      </Section>
    </div>
  );
}
