import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import {
  ArrowLeftRight,
  FolderTree,
  Gamepad2,
  LayoutGrid,
  MonitorPlay,
  PackagePlus,
  Play as PlayIcon,
  Plus,
  Settings as SettingsIcon,
  Wrench,
} from "lucide-react";

import { rpStatus } from "../../api/remotePlay";
import { Dialog } from "../../components/Dialog";
import { useConsolesStore, type SavedConsole } from "../../state/consoles";
import { useTr } from "../../state/lang";
import { useSelectedConsole } from "../../state/selectedConsole";
import { useTvModeStore } from "../../state/tvMode";
import { useStreamLaunch } from "../Play/game/streamLaunch";
import { tvCardState, tvFocusTarget, tvPrimary, tvPrimaryRoute, type TvCardState } from "./tvCard";

/** How often the card reads the Remote Play state while it is on show. */
const STATUS_POLL_MS = 5000;

/** A big button for a remote: one look, focus ring from the app's TV styles (index.css). */
export function TvButton({
  primary = false,
  icon,
  children,
  onClick,
  testId,
}: {
  primary?: boolean;
  icon: ReactNode;
  children: ReactNode;
  onClick: () => void;
  testId: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      data-testid={testId}
      data-tv-primary={primary ? "" : undefined}
      className={`inline-flex min-h-14 min-w-0 max-w-full items-center justify-center gap-3 rounded-2xl px-6 py-3 text-start text-lg font-semibold transition-colors sm:min-h-16 sm:px-8 sm:text-xl ${
        primary
          ? "bg-[image:var(--accent-fill)] text-[var(--color-accent-contrast)] hover:brightness-110"
          : "border border-[var(--color-border)] bg-[var(--color-surface-3)] text-[var(--color-text)] hover:bg-[var(--color-surface-raised)]"
      }`}
    >
      <span className="shrink-0" aria-hidden>
        {icon}
      </span>
      <span className="min-w-0 break-words">{children}</span>
    </button>
  );
}

/** One line for the PS4's state. */
function stateLine(tr: ReturnType<typeof useTr>, state: TvCardState): string {
  switch (state) {
    case "playing":
      return tr("tv_state_playing");
    case "setup":
      return tr("tv_state_setup");
    case "ready":
      return tr("tv_state_ready");
    case "checking":
      return tr("checking");
    default:
      return tr("tv_state_none");
  }
}

/** Pick the PS4 to play (TV mode with more than one). */
function ConsolePicker({
  consoles,
  selected,
  onPick,
  onClose,
}: {
  consoles: SavedConsole[];
  selected: string | null;
  onPick: (addr: string) => void;
  onClose: () => void;
}) {
  const tr = useTr();
  return (
    <Dialog title={tr("tv_switch_console")} onClose={onClose}>
      <ul className="flex flex-col gap-3" data-testid="tv-console-list">
        {consoles.map((c) => {
          const current = c.addr === selected;
          return (
            <li key={c.addr}>
              <button
                type="button"
                onClick={() => onPick(c.addr)}
                aria-current={current ? "true" : undefined}
                className={`flex min-h-14 w-full items-center gap-4 rounded-2xl border px-5 py-3 text-start text-lg font-semibold ${
                  current
                    ? "border-[var(--color-accent)] bg-[var(--color-accent-soft)]"
                    : "border-[var(--color-border)] bg-[var(--color-surface-3)] hover:bg-[var(--color-surface-raised)]"
                }`}
                data-testid={`tv-console-${c.addr}`}
              >
                <span className="min-w-0 flex-1 break-words">{c.name || c.addr}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </Dialog>
  );
}

/**
 * TV mode's home: the selected PS4 as one large card with Remote Play a single press away, then
 * the main screens, a console switcher, Settings and the full app. Ported from PS5Upload's TV mode.
 */
export default function TvHome() {
  const tr = useTr();
  // Each PS4 keeps its own copy of this screen, so a fixed id would be on the page twice.
  const nameId = useId();
  const navigate = useNavigate();
  const ps4 = useSelectedConsole();
  const consoles = useConsolesStore((s) => s.consoles);
  const select = useConsolesStore((s) => s.select);
  const setFullApp = useTvModeStore((s) => s.setFullApp);
  const addr = ps4?.addr ?? "";
  const [rp, setRp] = useState<{ addr: string; paired: boolean; streaming: boolean } | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);

  // What Remote Play knows of this PS4: paired, and whether a session runs.
  useEffect(() => {
    if (!addr) return;
    let live = true;
    const read = () =>
      rpStatus(addr, { quiet: true })
        .then((s) => {
          if (live) setRp({ addr, paired: s.registered, streaming: s.session !== "idle" });
        })
        .catch(() => {
          // The engine did not answer: Remote Play's own screen says why.
          if (live) setRp({ addr, paired: true, streaming: false });
        });
    void read();
    const t = setInterval(() => void read(), STATUS_POLL_MS);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [addr]);

  const known = rp && rp.addr === addr ? rp : null;
  const state = tvCardState({ hasConsole: !!ps4, paired: known ? known.paired : null, streaming: !!known?.streaming });
  const primary = tvPrimary(state);

  // The remote starts on the main button, and again when the card turns into another one while
  // nothing else in the screen has the focus.
  const box = useRef<HTMLDivElement>(null);
  const firstFocus = useRef(true);
  useEffect(() => {
    const a = document.activeElement;
    const free = !a || a === document.body || !a.isConnected || !box.current?.contains(a);
    if (!firstFocus.current && !free) return;
    firstFocus.current = false;
    box.current?.querySelector<HTMLElement>(`[data-testid="${tvFocusTarget(primary)}"]`)?.focus({ preventScroll: true });
  }, [primary]);

  const go = (to: string) => navigate(to);
  const fullApp = () => {
    setFullApp(true);
    navigate("/home");
  };

  const name = ps4 ? ps4.name || ps4.addr : tr("tv_no_console_title");
  return (
    <div ref={box} className="mx-auto flex w-full max-w-5xl flex-col gap-6 px-4 py-6 sm:px-10 sm:py-8" data-testid="tv-home">
      <header className="flex flex-wrap items-center gap-3">
        <img src="./logo-square.png" alt="" className="h-10 w-10 rounded-xl" />
        <span className="text-2xl font-semibold tracking-[-0.02em]">PS4Upload</span>
        <div className="ms-auto">
          <TvButton icon={<LayoutGrid size={22} />} onClick={fullApp} testId="tv-full-app">
            {tr("tv_full_app")}
          </TvButton>
        </div>
      </header>

      <section
        className="rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-raised)] p-6 shadow-[var(--shadow-2)] sm:p-8"
        aria-labelledby={nameId}
        data-testid="tv-console"
        data-state={state}
      >
        <div className="flex items-start gap-5">
          <span className="hidden h-20 w-20 shrink-0 place-items-center rounded-3xl bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)] sm:grid">
            <MonitorPlay size={40} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <h1 id={nameId} className="break-words text-3xl font-semibold sm:text-5xl" data-testid="tv-console-name">
              {name}
            </h1>
            <p className="mt-3 text-lg sm:text-2xl" data-testid="tv-console-state">
              {stateLine(tr, state)}
            </p>
          </div>
        </div>

        <div className="mt-6 flex flex-wrap gap-4">
          {primary === "add" && (
            <TvButton primary icon={<Plus size={26} />} onClick={() => go(tvPrimaryRoute(primary))} testId="tv-add">
              {tr("tv_add_console")}
            </TvButton>
          )}
          {primary === "setup" && (
            <TvButton primary icon={<Wrench size={26} />} onClick={() => go(tvPrimaryRoute(primary))} testId="tv-setup">
              {tr("tv_setup")}
            </TvButton>
          )}
          {primary === "play" && (
            <TvButton
              primary
              icon={<PlayIcon size={26} />}
              onClick={() => {
                // Asked of the Play screen, not started here: its Start has the guards (a friend's
                // game this app joined is left first).
                if (state === "ready") useStreamLaunch.getState().requestStream(addr);
                go(tvPrimaryRoute(primary));
              }}
              testId="tv-play"
            >
              {tr("nav_remote_play")}
            </TvButton>
          )}
          {primary === "resume" && (
            <TvButton primary icon={<PlayIcon size={26} />} onClick={() => go(tvPrimaryRoute(primary))} testId="tv-resume">
              {tr("tv_resume")}
            </TvButton>
          )}
          {consoles.length > 1 && (
            <TvButton icon={<ArrowLeftRight size={24} />} onClick={() => setPickerOpen(true)} testId="tv-switch">
              {tr("tv_switch_console")}
            </TvButton>
          )}
        </div>
      </section>

      <nav aria-label={tr("nav_label")} className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <TvButton icon={<PackagePlus size={24} />} onClick={() => go("/install")} testId="tv-go-install">
          {tr("nav_install")}
        </TvButton>
        <TvButton icon={<Gamepad2 size={24} />} onClick={() => go("/games")} testId="tv-go-games">
          {tr("nav_games")}
        </TvButton>
        <TvButton icon={<FolderTree size={24} />} onClick={() => go("/files")} testId="tv-go-files">
          {tr("nav_files")}
        </TvButton>
        <TvButton icon={<SettingsIcon size={24} />} onClick={() => go("/settings")} testId="tv-go-settings">
          {tr("nav_settings")}
        </TvButton>
      </nav>

      {pickerOpen && (
        <ConsolePicker
          consoles={consoles}
          selected={ps4?.addr ?? null}
          onClose={() => setPickerOpen(false)}
          onPick={(a) => {
            setPickerOpen(false);
            if (a !== ps4?.addr) select(a);
          }}
        />
      )}
    </div>
  );
}
