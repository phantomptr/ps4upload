// Settings › Home Assistant (engine home_assistant.rs): the address of the person's
// MQTT broker, and whether Home Assistant may wake and rest a PS4. The PS4s then appear there.

import { useCallback, useEffect, useState } from "react";

import {
  homeAssistant,
  setHomeAssistant,
  type HomeAssistantPatch,
  type HomeAssistantView,
  type HomeAssistantWords,
} from "../../api/homeAssistant";
import { EngineError } from "../../api/engine";
import { errorText } from "../../lib/errorText";
import { useTr } from "../../state/lang";
import { Button } from "../Button";
import { Input } from "../Input";
import { Toggle } from "../Toggle";

type Tr = ReturnType<typeof useTr>;

interface Draft {
  host: string;
  port: string;
  user: string;
  /** Empty: the one kept stays. */
  password: string;
}

const draftOf = (v: HomeAssistantView): Draft => ({
  host: v.host,
  port: String(v.port),
  user: v.user,
  password: "",
});

export function haWords(tr: Tr): HomeAssistantWords {
  return {
    state: tr("ha_word_state"),
    game: tr("ha_word_game"),
    cpu: tr("ha_word_cpu"),
    soc: tr("ha_word_soc"),
    wake: tr("ha_word_wake"),
    rest: tr("minion_power_rest"),
  };
}

/** What Connect sends. The password only when one was typed, or when there is no user any more
 *  (a broker takes no password without one). */
export function haPatch(d: Draft, had: HomeAssistantView, words: HomeAssistantWords): HomeAssistantPatch {
  const user = d.user.trim();
  return {
    enabled: true,
    host: d.host.trim(),
    port: Number(d.port) || 0,
    user,
    words,
    ...(d.password ? { password: d.password } : !user && had.has_password ? { password: "" } : {}),
  };
}

/** The engine names what is wrong with the address in words a person can use; the rest as
 *  everywhere. */
function haError(e: unknown, tr: Tr): string {
  return e instanceof EngineError && (e.code === "host" || e.code === "port") ? e.message : errorText(tr, e);
}

/** How long after a change the state is asked again: the connection takes a moment. */
const POLL_MS = 3000;

export function HomeAssistantSettings() {
  const tr = useTr();
  const [view, setView] = useState<HomeAssistantView | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Why the state could not be read; gone with the next read that works. */
  const [unread, setUnread] = useState<string | null>(null);

  const read = useCallback(async () => {
    try {
      const v = await homeAssistant({ quiet: true });
      setView(v);
      setDraft((d) => d ?? draftOf(v));
      setUnread(null);
    } catch (e) {
      setUnread(haError(e, tr));
    }
  }, [tr]);
  useEffect(() => {
    void read();
  }, [read]);
  const on = view?.enabled ?? false;
  useEffect(() => {
    if (!on) return;
    const t = setInterval(() => void read(), POLL_MS);
    return () => clearInterval(t);
  }, [on, read]);

  const send = async (patch: HomeAssistantPatch) => {
    setBusy(true);
    setError(null);
    try {
      const v = await setHomeAssistant(patch);
      setView(v);
      setDraft(draftOf(v));
    } catch (e) {
      setError(haError(e, tr));
    } finally {
      setBusy(false);
    }
  };

  const problem = error ?? unread;
  if (!view || !draft) return problem ? <p className="text-sm text-[var(--color-bad)]">{problem}</p> : null;
  const edit = (p: Partial<Draft>) => setDraft({ ...draft, ...p });
  const changed =
    draft.host.trim() !== view.host ||
    draft.port !== String(view.port) ||
    draft.user.trim() !== view.user ||
    draft.password !== "";
  return (
    <div className="space-y-3" data-testid="ha-settings">
      <p className="text-sm text-[var(--color-muted)]">
        {tr("ha_hint_v1")} {tr("np_untested")}
      </p>
      <form
        className="grid gap-3 sm:grid-cols-2"
        onSubmit={(e) => {
          e.preventDefault();
          void send(haPatch(draft, view, haWords(tr)));
        }}
      >
        <Input
          label={tr("ha_host")}
          placeholder="192.168.1.20"
          value={draft.host}
          onChange={(e) => edit({ host: e.target.value })}
          autoCapitalize="none"
          spellCheck={false}
          data-testid="ha-host"
        />
        <Input
          label={tr("sources_port")}
          inputMode="numeric"
          value={draft.port}
          onChange={(e) => edit({ port: e.target.value.replace(/\D/g, "").slice(0, 5) })}
        />
        <Input
          label={tr("ha_user")}
          value={draft.user}
          onChange={(e) => edit({ user: e.target.value })}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
        />
        <Input
          label={tr("sources_password")}
          type="password"
          value={draft.password}
          // The saved one belongs to the saved broker, and is not sent to another.
          placeholder={view.has_password && draft.host.trim() === view.host ? tr("alerts_kept") : ""}
          onChange={(e) => edit({ password: e.target.value })}
          autoComplete="new-password"
        />
        <div className="flex flex-wrap gap-2 sm:col-span-2">
          {(!on || changed) && (
            <Button type="submit" loading={busy} disabled={!draft.host.trim()} data-testid="ha-connect">
              {on ? tr("save") : tr("ha_connect")}
            </Button>
          )}
          {on && (
            <Button variant="secondary" disabled={busy} onClick={() => void send({ enabled: false })}>
              {tr("ha_turn_off")}
            </Button>
          )}
        </div>
      </form>
      {on && (
        <p className="text-sm" role="status" data-testid="ha-status">
          {view.connected
            ? view.consoles.length > 0
              ? tr("ha_connected", { names: view.consoles.join(", ") })
              : tr("ha_connected_none")
            : view.error
              ? `${tr("ha_not_connected")}: ${view.error}`
              : tr("ha_connecting")}
        </p>
      )}
      <Toggle
        checked={view.control}
        disabled={busy}
        onChange={(control) => void send({ control, words: haWords(tr) })}
        label={tr("ha_control")}
        hint={tr("ha_control_hint")}
      />
      {error && (
        <p className="text-sm text-[var(--color-bad)]" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
