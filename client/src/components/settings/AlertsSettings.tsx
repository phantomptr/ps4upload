// Settings › Notifications › Alerts on your phone (engine alerts.rs): a message away from this
// screen when an install finishes, an upload fails or a PS4 runs hot. The engine sends them, so
// they come with the app closed too, as long as the engine runs.

import { useEffect, useState } from "react";

import {
  addAlert,
  ALERT_EVENTS,
  ALERT_KINDS,
  changeAlert,
  hhmmOf,
  listAlerts,
  minutesOf,
  removeAlert,
  testAlert,
  thisZone,
  type AlertEvent,
  type AlertInput,
  type AlertKind,
  type AlertTarget,
} from "../../api/alerts";
import { EngineError } from "../../api/engine";
import { errorText } from "../../lib/errorText";
import { useTr } from "../../state/lang";
import { Button } from "../Button";
import { Input } from "../Input";
import { Select } from "../Select";
import { Toggle } from "../Toggle";

type Tr = ReturnType<typeof useTr>;

const SERVICE: Record<Exclude<AlertKind, "webhook">, string> = {
  ntfy: "ntfy",
  discord: "Discord",
  telegram: "Telegram",
};

function kindName(kind: AlertKind, tr: Tr): string {
  return kind === "webhook" ? tr("alerts_kind_webhook") : SERVICE[kind];
}

function eventName(e: AlertEvent, tr: Tr): string {
  switch (e) {
    case "install_done":
      return tr("alerts_ev_install_done");
    case "install_failed":
      return tr("alerts_ev_install_failed");
    case "transfer_done":
      return tr("alerts_ev_transfer_done");
    case "transfer_failed":
      return tr("alerts_ev_transfer_failed");
    case "backup_done":
      return tr("alerts_ev_backup_done");
    case "backup_failed":
      return tr("alerts_ev_backup_failed");
    case "too_hot":
      return tr("alerts_ev_too_hot");
    case "automation_done":
      return tr("alerts_ev_automation_done");
    case "automation_failed":
      return tr("alerts_ev_automation_failed");
    case "reminder":
      return tr("schedule_action_reminder");
    case "friend_asks":
      return tr("alerts_ev_friend_asks");
  }
}

/** The messages in the app's language. {name} is the game or file, {ps4} the console, {why} what
 *  went wrong: the engine fills them in, so they stay as they are. */
export function alertTexts(tr: Tr): Record<string, string> {
  const v = { name: "{name}", ps4: "{ps4}", why: "{why}" };
  return {
    install_done: tr("alerts_msg_install_done", v),
    install_failed: tr("alerts_msg_install_failed", v),
    transfer_done: tr("alerts_msg_transfer_done", v),
    transfer_failed: tr("alerts_msg_transfer_failed", v),
    backup_done: tr("alerts_msg_backup_done", v),
    backup_failed: tr("alerts_msg_backup_failed", v),
    too_hot: tr("alerts_msg_too_hot", v),
    automation_done: tr("alerts_msg_automation_done", v),
    automation_failed: tr("alerts_msg_automation_failed", v),
    // What the person wrote is the whole message.
    reminder: v.name,
    friend_asks: tr("alerts_msg_friend_asks", v),
    test: tr("alerts_msg_test"),
  };
}

/** What stands in the way, in the app's language where the engine named it. */
export function alertErrorText(e: unknown, tr: Tr): string {
  switch (e instanceof EngineError ? e.code : "") {
    case "url":
      return tr("alerts_err_url");
    case "ntfy":
      return tr("alerts_err_ntfy");
    case "discord":
      return tr("alerts_err_discord");
    case "token":
      return tr("alerts_err_token");
    case "chat":
      return tr("alerts_err_chat");
    case "not_sent":
      return tr("alerts_err_not_sent", { why: (e as Error).message });
    default:
      return errorText(tr, e);
  }
}

const DEFAULT_EVENTS: AlertEvent[] = [
  "install_done",
  "install_failed",
  "transfer_failed",
  "backup_failed",
  "too_hot",
  "automation_failed",
];

interface Draft {
  kind: AlertKind;
  name: string;
  events: AlertEvent[];
  url: string;
  token: string;
  chat: string;
  quiet: boolean;
  from: string;
  to: string;
}

export function draftOf(t: AlertTarget | null): Draft {
  return {
    kind: t?.kind ?? "ntfy",
    name: t?.name ?? "",
    events: t?.events ?? DEFAULT_EVENTS,
    url: "",
    token: "",
    chat: "",
    quiet: !!t?.quiet,
    from: hhmmOf(t?.quiet?.from_min ?? 22 * 60),
    to: hhmmOf(t?.quiet?.to_min ?? 8 * 60),
  };
}

/** What is sent for a draft. A secret left empty while editing is left out, so the engine keeps
 *  the one it has. */
export function inputOf(d: Draft, editing: boolean, texts: Record<string, string>): AlertInput {
  const from = minutesOf(d.from);
  const to = minutesOf(d.to);
  const secret = (v: string) => (editing && !v.trim() ? undefined : v.trim());
  return {
    ...(editing ? {} : { kind: d.kind }),
    name: d.name.trim(),
    events: d.events,
    texts,
    quiet:
      d.quiet && from !== null && to !== null && from !== to
        ? { from_min: from, to_min: to, utc_offset_min: -new Date().getTimezoneOffset(), zone: thisZone() }
        : null,
    ...(d.kind === "telegram"
      ? { token: secret(d.token), chat: secret(d.chat) }
      : { url: secret(d.url), ...(d.kind === "discord" ? {} : { token: secret(d.token) }) }),
  };
}

export function AlertsSettings() {
  const tr = useTr();
  const [targets, setTargets] = useState<AlertTarget[] | null>(null);
  const [editing, setEditing] = useState<AlertTarget | "new" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<{ id: string; text: string; ok: boolean } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    let gone = false;
    listAlerts().then(
      (t) => !gone && setTargets(t),
      (e) => !gone && setError(errorText(tr, e)),
    );
    return () => {
      gone = true;
    };
  }, [tr]);

  const run = async (id: string, work: () => Promise<void>) => {
    setBusy(id);
    setNote(null);
    try {
      await work();
    } catch (e) {
      setNote({ id, text: alertErrorText(e, tr), ok: false });
    } finally {
      setBusy(null);
    }
  };
  const reload = async () => setTargets(await listAlerts());

  return (
    <div className="space-y-3 text-sm" data-testid="alerts-settings">
      <p className="text-xs text-[var(--color-muted)]">
        {tr("alerts_intro")} {tr("np_untested")}
      </p>
      {error && (
        <p role="alert" className="text-xs text-[var(--color-bad)]">
          {error}
        </p>
      )}
      {targets?.map((t) =>
        editing !== "new" && editing?.id === t.id ? (
          <AlertForm
            key={t.id}
            target={t}
            onCancel={() => setEditing(null)}
            onSave={async (input) => {
              await changeAlert(t.id, input);
              await reload();
              setEditing(null);
            }}
          />
        ) : (
          <div
            key={t.id}
            data-testid="alert-target"
            className="space-y-2 rounded-[var(--radius-card)] border border-[var(--color-border)] p-3"
          >
            <Toggle
              checked={t.enabled}
              disabled={busy === t.id}
              onChange={(on) =>
                void run(t.id, async () => {
                  await changeAlert(t.id, { enabled: on });
                  await reload();
                })
              }
              label={t.name || kindName(t.kind, tr)}
              hint={`${kindName(t.kind, tr)} · ${t.events.map((e) => eventName(e, tr)).join(", ")}`}
            />
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                disabled={busy === t.id}
                onClick={() =>
                  void run(t.id, async () => {
                    await testAlert(t.id);
                    setNote({ id: t.id, text: tr("alerts_test_ok"), ok: true });
                  })
                }
              >
                {tr("alerts_test")}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setEditing(t)}>
                {tr("alerts_edit")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy === t.id}
                onClick={() =>
                  void run(t.id, async () => {
                    await removeAlert(t.id);
                    await reload();
                  })
                }
              >
                {tr("remove")}
              </Button>
            </div>
            {note?.id === t.id && (
              <p
                role="status"
                className={`text-xs ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}
              >
                {note.text}
              </p>
            )}
          </div>
        ),
      )}
      {editing === "new" ? (
        <AlertForm
          target={null}
          onCancel={() => setEditing(null)}
          onSave={async (input) => {
            await addAlert(input);
            await reload();
            setEditing(null);
          }}
        />
      ) : (
        targets && (
          <Button size="sm" variant="primary" onClick={() => setEditing("new")}>
            {tr("alerts_add")}
          </Button>
        )
      )}
    </div>
  );
}

function AlertForm({
  target,
  onSave,
  onCancel,
}: {
  target: AlertTarget | null;
  onSave: (input: AlertInput) => Promise<void>;
  onCancel: () => void;
}) {
  const tr = useTr();
  const [d, setD] = useState<Draft>(() => draftOf(target));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const set = (p: Partial<Draft>) => {
    setD((cur) => ({ ...cur, ...p }));
    setError(null);
  };
  const kept = target ? tr("alerts_kept") : undefined;
  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      await onSave(inputOf(d, !!target, alertTexts(tr)));
    } catch (e) {
      setError(alertErrorText(e, tr));
      setBusy(false);
    }
  };
  const help: Record<AlertKind, string> = {
    ntfy: tr("alerts_help_ntfy"),
    discord: tr("alerts_help_discord"),
    telegram: tr("alerts_help_telegram"),
    webhook: tr("alerts_help_webhook"),
  };
  return (
    <form
      data-testid="alert-form"
      className="space-y-3 rounded-[var(--radius-card)] border border-[var(--color-border)] p-3"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      {!target && (
        <Select
          label={tr("alerts_where")}
          value={d.kind}
          onChange={(e) => set({ kind: e.target.value as AlertKind })}
          options={ALERT_KINDS.map((k) => ({ value: k, label: kindName(k, tr) }))}
        />
      )}
      <p className="text-xs text-[var(--color-muted)]">{help[d.kind]}</p>
      {d.kind === "telegram" ? (
        <>
          <Input
            type="password"
            autoComplete="off"
            label={tr("alerts_bot_token")}
            hint={kept}
            value={d.token}
            onChange={(e) => set({ token: e.target.value })}
          />
          <Input
            autoComplete="off"
            label={tr("alerts_chat")}
            hint={kept}
            value={d.chat}
            onChange={(e) => set({ chat: e.target.value })}
          />
        </>
      ) : (
        <>
          <Input
            type="url"
            autoComplete="off"
            spellCheck={false}
            label={
              d.kind === "ntfy"
                ? tr("alerts_topic")
                : tr("alerts_address")
            }
            placeholder={d.kind === "ntfy" ? "https://ntfy.sh/my-topic" : "https://"}
            hint={kept}
            value={d.url}
            onChange={(e) => set({ url: e.target.value })}
          />
          {d.kind !== "discord" && (
            <Input
              type="password"
              autoComplete="off"
              label={tr("alerts_access_token")}
              // A new address: the engine does not send the old one's token there.
              hint={d.url.trim() ? undefined : kept}
              value={d.token}
              onChange={(e) => set({ token: e.target.value })}
            />
          )}
        </>
      )}
      <Input
        label={tr("alerts_name")}
        maxLength={60}
        value={d.name}
        onChange={(e) => set({ name: e.target.value })}
      />
      <fieldset className="space-y-1">
        <legend className="mb-1 text-xs font-medium">{tr("alerts_tell_me")}</legend>
        {ALERT_EVENTS.map((ev) => (
          <label key={ev} className="flex min-h-[32px] items-center gap-2">
            <input
              type="checkbox"
              checked={d.events.includes(ev)}
              onChange={(e) =>
                set({ events: e.target.checked ? [...d.events, ev] : d.events.filter((x) => x !== ev) })
              }
            />
            {eventName(ev, tr)}
          </label>
        ))}
      </fieldset>
      <Toggle
        checked={d.quiet}
        onChange={(quiet) => set({ quiet })}
        label={tr("alerts_quiet")}
        hint={tr("alerts_quiet_hint")}
      />
      {d.quiet && (
        <div className="flex flex-wrap gap-2">
          <Input
            type="time"
            block={false}
            label={tr("alerts_quiet_from")}
            value={d.from}
            onChange={(e) => set({ from: e.target.value })}
          />
          <Input
            type="time"
            block={false}
            label={tr("alerts_quiet_to")}
            value={d.to}
            onChange={(e) => set({ to: e.target.value })}
          />
        </div>
      )}
      {error && (
        <p role="alert" className="text-xs text-[var(--color-bad)]">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <Button type="submit" size="sm" variant="primary" disabled={busy || d.events.length === 0}>
          {tr("save")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
          {tr("cancel")}
        </Button>
      </div>
    </form>
  );
}
