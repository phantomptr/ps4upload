/**
 * Safe localStorage wrappers. `localStorage.setItem` throws in private browsing (quota 0), when
 * the quota is full, or when storage is turned off by policy. The app keeps only small,
 * rebuildable settings there, so a failed read or write must never crash the UI.
 */

/** Told the key of every write and removal (lib/sharedPrefs sends the shared ones, and
 *  state/userConfig writes the settings file). */
const writeListeners = new Set<(key: string) => void>();

export function onStorageWrite(fn: (key: string) => void): () => void {
  writeListeners.add(fn);
  return () => writeListeners.delete(fn);
}

let closed = false;

/** Nothing is written or removed any more: a reset cleared the storage, and the page still runs
 *  until it is loaded again. */
export function closeStorage(on = true): void {
  closed = on;
}

/** The app is being reset: what keeps devices the same must not bring anything back. */
export function storageClosed(): boolean {
  return closed;
}

function wrote(key: string): void {
  for (const fn of writeListeners) {
    try {
      fn(key);
    } catch (e) {
      console.warn(`storage write listener failed for key "${key}":`, e);
    }
  }
}

export function safeSetItem(key: string, value: string): void {
  if (closed) return;
  try {
    window.localStorage.setItem(key, value);
  } catch (e) {
    console.warn(`localStorage.setItem failed for key "${key}":`, e);
    return;
  }
  wrote(key);
}

export function safeRemoveItem(key: string): void {
  if (closed) return;
  try {
    window.localStorage.removeItem(key);
  } catch (e) {
    console.warn(`localStorage.removeItem failed for key "${key}":`, e);
    return;
  }
  wrote(key);
}

export function safeGetItem(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch (e) {
    console.warn(`localStorage.getItem failed for key "${key}":`, e);
    return null;
  }
}
