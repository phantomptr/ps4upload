/**
 * Settings that change underneath the app: a sync writes a setting another browser or device
 * changed straight into storage, and the store that owns it reads it again here, so the change
 * shows at once. Without this the running app kept its old value in memory and later saved it back.
 */

type Reload = () => void;

const reloaders = new Map<string, Reload>();

/** `reload` reads `keys` from storage into its store again (setState only, never a storage
 *  write). A component that reads storage itself listens for SHARED_EVENT (lib/sharedPrefs). */
export function registerSettingReload(keys: readonly string[], reload: Reload): void {
  for (const k of keys) reloaders.set(k, reload);
}

/** Reads `keys` again in their stores. Returns the keys no store claims. */
export function reloadSettings(keys: readonly string[]): string[] {
  const done = new Set<Reload>();
  const unclaimed: string[] = [];
  for (const k of keys) {
    const r = reloaders.get(k);
    if (!r) {
      unclaimed.push(k);
      continue;
    }
    if (done.has(r)) continue;
    done.add(r);
    try {
      r();
    } catch (e) {
      console.warn("[live-settings]", k, e instanceof Error ? e.message : e);
      unclaimed.push(k);
    }
  }
  return unclaimed;
}
