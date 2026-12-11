import { useEffect, useState } from "react";
import { Container, MonitorSmartphone, Monitor, ShieldCheck, Smartphone, type LucideIcon } from "lucide-react";
import { meshDevice, meshRequireApproval, setMeshName, type MeshDevice } from "../api/mesh";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatAgo } from "../lib/formatDate";
import { useTr } from "../state/lang";
import { deviceName, itemText, pollMesh, refreshMesh, useMesh } from "../state/mesh";
import { Badge } from "./Badge";
import { Button } from "./Button";
import { useConfirm, usePrompt } from "./ConfirmDialog";
import { EmptyState } from "./EmptyState";
import { Spinner } from "./Spinner";
import { Toggle } from "./Toggle";

/** How often an open card reads the list. */
const EVERY_MS = 5000;

export const KIND_ICON: Record<string, LucideIcon> = { desktop: Monitor, android: Smartphone, ios: Smartphone, docker: Container };

function Kind({ kind, online }: { kind: string; online: boolean }) {
  const Icon = KIND_ICON[kind] ?? MonitorSmartphone;
  return (
    <Icon className={`mt-0.5 h-5 w-5 shrink-0 ${online ? "text-[var(--color-good)]" : "text-[var(--color-muted)]"}`} aria-hidden />
  );
}

const KIND_KEY: Record<string, string> = {
  desktop: "mesh_kind_desktop",
  android: "mesh_kind_android",
  ios: "mesh_kind_ios",
  docker: "mesh_kind_docker",
};

/** How many browsers use the PS4 through this device (a web page's engine). */
const browsers = (d: MeshDevice) => d.activity.find((a) => a.kind === "browsers")?.count ?? 0;

/** This device, then those connected now, the others, and the blocked ones last. */
export function sortDevices(devices: readonly MeshDevice[], you: string): MeshDevice[] {
  const rank = (d: MeshDevice) => (d.id === you ? 0 : d.blocked ? 3 : d.online ? 1 : 2);
  return [...devices].sort((a, b) => rank(a) - rank(b) || b.last - a.last);
}

/** The devices that use a PS4 (Connection › Devices): who they are, who is connected now, the ones
 *  asking to be let in, and whether the PS4 asks first. */
export function DevicesSection({ addr, name }: { addr: string; name: string }) {
  const tr = useTr();
  const { state, supported, error: unread, at } = useMesh(addr);
  const { confirm, dialog } = useConfirm();
  const { prompt, dialog: promptDialog } = usePrompt();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    void pollMesh(addr);
    const id = setInterval(() => {
      if (document.visibilityState !== "hidden") void pollMesh(addr);
    }, EVERY_MS);
    return () => clearInterval(id);
  }, [addr]);
  if (supported === false) return <EmptyState icon={MonitorSmartphone} title={tr("mesh_old_helper")} />;
  if (!state && unread)
    return <EmptyState icon={MonitorSmartphone} title={tr("mesh_need_helper")} body={tr("mesh_need_helper_body")} />;
  if (!state)
    return (
      <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
        <Spinner />
        {tr("loading")}
      </p>
    );

  const run = async (what: string, f: () => Promise<unknown>) => {
    setBusy(true);
    setError("");
    logAction(`devices: ${what}`);
    try {
      await f();
      await refreshMesh(addr);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  // The PS4's clock says when a device was seen; this one's may be off.
  const clockOff = at - state.now;
  const ago = (ms: number) => formatAgo(ms + clockOff);

  const rename = async (d: MeshDevice) => {
    const next = await prompt({ title: tr("mesh_rename_title"), body: tr("mesh_rename_body"), defaultValue: deviceName(d) });
    if (next === null) return;
    await run("rename", async () => {
      if (d.id === state.you) await setMeshName(next);
      await meshDevice(addr, "rename", d.id, next);
    });
  };
  const remove = async (d: MeshDevice) => {
    const ok = await confirm({
      title: tr("mesh_remove_title", { name: deviceName(d) }),
      body: tr("mesh_remove_body"),
      confirmLabel: tr("mesh_remove"),
      danger: true,
    });
    if (ok) await run("remove", () => meshDevice(addr, "remove", d.id));
  };
  const block = async (d: MeshDevice) => {
    const ok = await confirm({
      title: tr("mesh_block_title", { name: deviceName(d) }),
      body: tr("mesh_block_body"),
      confirmLabel: tr("mesh_block"),
      danger: true,
    });
    if (ok) await run("block", () => meshDevice(addr, "block", d.id));
  };

  return (
    <section
      aria-label={tr("mesh_devices")}
      className="elev-1 flex flex-col gap-3 rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-4 sm:p-5"
      data-testid="devices"
    >
      {state.asks.map((a) => (
        <div
          key={a.id}
          className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] bg-[var(--color-accent-soft)] px-3 py-2 text-sm"
          data-testid="device-ask"
        >
          <ShieldCheck className="h-4 w-4 shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
          <span className="min-w-0 flex-1 basis-40 [overflow-wrap:anywhere]">
            {tr("cs_ask_line", { device: a.name || a.ip || tr("mesh_another_device"), console: name })}
          </span>
          <Button size="sm" variant="primary" disabled={busy} onClick={() => void run("allow", () => meshDevice(addr, "allow", a.id))}>
            {tr("cs_ask_allow")}
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run("decline", () => meshDevice(addr, "decline", a.id))}>
            {tr("cs_ask_decline")}
          </Button>
        </div>
      ))}
      <ul className="flex flex-col divide-y divide-[var(--color-border)]">
        {sortDevices(state.devices, state.you).map((d) => {
          const me = d.id === state.you;
          const work = d.activity.filter((a) => a.kind !== "browsers");
          return (
            <li key={d.id} className="flex flex-wrap items-start gap-x-3 gap-y-2 py-2" data-testid="device">
              <span className="flex min-w-0 flex-1 basis-52 items-start gap-3">
                <Kind kind={d.kind} online={d.online} />
                <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                  <span className="flex flex-wrap items-center gap-1.5 text-sm font-medium">
                    <span dir="auto">{deviceName(d)}</span>
                    {me && <Badge tone="accent">{tr("mesh_this_device")}</Badge>}
                    {d.blocked ? (
                      <Badge tone="bad">{tr("mesh_blocked")}</Badge>
                    ) : d.online ? (
                      <Badge tone="good" dot>
                        {tr("mesh_online")}
                      </Badge>
                    ) : (
                      d.last > 0 && <Badge>{tr("mesh_last_seen", { ago: ago(d.last) })}</Badge>
                    )}
                  </span>
                  <span className="block text-xs text-[var(--color-muted)]">
                    {[tr(KIND_KEY[d.kind] ?? "mesh_kind_unknown"), d.os, d.app && `v${d.app}`, d.ip, d.first > 0 && tr("mesh_first_seen", { when: ago(d.first) })]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                  {!d.blocked && work.map((a, i) => (
                    <span key={i} className="block text-xs">
                      {itemText(tr, a)}
                    </span>
                  ))}
                  {!d.blocked && browsers(d) > 0 && (
                    <span className="block text-xs text-[var(--color-muted)]">{tr("mesh_browsers", { count: browsers(d) })}</span>
                  )}
                  {!d.blocked && d.online && work.length === 0 && browsers(d) === 0 && (
                    <span className="block text-xs text-[var(--color-muted)]">{tr("mesh_idle")}</span>
                  )}
                </span>
              </span>
              <span className="flex flex-wrap gap-1">
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => void rename(d)}>
                  {tr("mesh_rename")}
                </Button>
                {!me && !d.online && !d.blocked && (
                  <Button size="sm" variant="ghost" disabled={busy} onClick={() => void remove(d)}>
                    {tr("mesh_remove")}
                  </Button>
                )}
                {!me &&
                  (d.blocked ? (
                    <Button size="sm" disabled={busy} onClick={() => void run("unblock", () => meshDevice(addr, "unblock", d.id))}>
                      {tr("mesh_unblock")}
                    </Button>
                  ) : (
                    <Button size="sm" variant="danger" disabled={busy} onClick={() => void block(d)}>
                      {tr("mesh_block")}
                    </Button>
                  ))}
              </span>
            </li>
          );
        })}
      </ul>
      {state.events.length > 0 && (
        <div data-testid="devices-recent">
          <h3 className="mb-1 text-sm font-semibold">{tr("mesh_recent")}</h3>
          <ul className="space-y-1 text-sm">
            {[...state.events]
              .reverse()
              .slice(0, 12)
              .map((e) => (
                <li key={e.seq} className="flex gap-2">
                  <span className="shrink-0 text-xs text-[var(--color-muted)] tabular-nums">{ago(e.at)}</span>
                  <span className="min-w-0 [overflow-wrap:anywhere]">{e.text}</span>
                </li>
              ))}
          </ul>
        </div>
      )}
      <Toggle
        checked={state.requireApproval}
        disabled={busy}
        onChange={(on) => void run("ask first", () => meshRequireApproval(addr, on))}
        label={tr("mesh_require_approval")}
        hint={tr("mesh_ask_first_hint")}
        testId="devices-ask-first"
      />
      <p className="text-xs text-[var(--color-muted)]">{tr("np_untested")}</p>
      {error && (
        <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
      {dialog}
      {promptDialog}
    </section>
  );
}
