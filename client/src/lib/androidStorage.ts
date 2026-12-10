// The phone's own files, read where they are. Android's file window gives content:// addresses,
// which the engine cannot open, so each file picked there is copied into the app first; with
// storage access the app shows the folders itself (components/PhoneFiles.tsx) and the engine
// reads a file of many GB, or a whole folder, in place. MainActivity's StorageAccess.kt
// (scripts/release/android-postinit-patch.sh, step 14). Absent everywhere but the Android app.

interface StorageBridge {
  /** Android 7 to 10: the access is a prompt in the app, not a page in Settings. */
  usesPrompt(): boolean;
  granted(): boolean;
  request(): void;
  /** A JSON array of folders: the phone's storage, then its SD cards and USB drives. */
  roots(): string;
}

function bridge(): StorageBridge | undefined {
  if (typeof window === "undefined") return undefined;
  return (window as unknown as { PS4UploadStorage?: StorageBridge }).PS4UploadStorage;
}

function ask<T>(call: (b: StorageBridge) => T, otherwise: T): T {
  const b = bridge();
  if (!b) return otherwise;
  try {
    return call(b);
  } catch {
    return otherwise;
  }
}

/** This is the Android app, which can show the phone's folders (once it is allowed to). */
export function canBrowsePhone(): boolean {
  return bridge() !== undefined;
}

export const storageUsesPrompt = (): boolean => ask((b) => b.usesPrompt(), false);
export const storageGranted = (): boolean => ask((b) => b.granted(), false);
export const requestStorage = (): void => ask((b) => b.request(), undefined);

export function storageRoots(): string[] {
  return ask((b) => {
    const v: unknown = JSON.parse(b.roots());
    return Array.isArray(v) ? v.filter((p): p is string => typeof p === "string" && p.startsWith("/")) : [];
  }, []);
}
