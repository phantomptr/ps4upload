/**
 * What a helper send would do to the helper already running: nothing (it is the same one), take a
 * newer one away, or stop what other devices do on the PS4. Pure; state/helperSend asks.
 */
import type { ConsoleStatus, HelperBusy } from "../api/engine";
import type { MeshActivityItem, MeshDevice, MeshState } from "../api/mesh";
import { deviceName, itemText, othersBusy } from "../state/mesh";
import { compareVersions } from "./version";

type Tr = (key: string, vars?: Record<string, string | number>) => string;

export interface ReplaceCheck {
  /** This very version already runs. */
  same: string | null;
  /** The running helper is newer than this app's. */
  downgrade: { running: string; ours: string } | null;
  /** Other devices with work on this PS4 now. */
  busy: { device: MeshDevice; items: MeshActivityItem[] }[];
  /** What the PS4 itself says a restart would stop. */
  work: HelperBusy | null;
}

/** `ours`: the version this app would send. Null when nothing runs there to replace. */
export function replaceCheck(status: ConsoleStatus | null, mesh: MeshState | null, ours: string | null): ReplaceCheck | null {
  if (!status?.helperUp) return null;
  const running = status.helperVersion;
  const cmp = running && ours ? compareVersions(running, ours) : null;
  return {
    same: cmp === 0 && status.paired !== false ? running! : null,
    downgrade: cmp !== null && cmp > 0 ? { running: running!, ours: ours! } : null,
    busy: othersBusy(mesh),
    work: status.busy && !status.busy.idle ? status.busy : null,
  };
}

/** "MacBook: Upload Game.pkg 42%; Pixel: Install Demo" */
export function busyText(tr: Tr, busy: ReplaceCheck["busy"]): string {
  return busy
    .map(({ device, items }) => `${deviceName(device)}: ${items.slice(0, 3).map((a) => itemText(tr, a)).join(", ")}`)
    .join("; ");
}

/** "a transfer, an install" */
export function workText(tr: Tr, b: HelperBusy): string {
  const parts: string[] = [];
  if (b.uploads > 0) parts.push(tr("helper_work_transfer"));
  if (b.install) parts.push(tr("helper_work_install"));
  if (b.extract) parts.push(tr("helper_work_extract"));
  if (b.saves > 0) parts.push(tr("helper_work_saves"));
  return parts.join(", ");
}
