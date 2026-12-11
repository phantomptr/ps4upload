/**
 * The desktop and phone apps' settings, written to a file (`~/.ps4upload/settings.json`; a phone's
 * is in the app's own folder) whenever one changes, so that they outlive the web view's storage: a
 * storage reset, a reinstall, a new user folder. The file is made to be read and edited by hand.
 *
 * localStorage stays where every setting is read from. At the next start the file is read once:
 * this device's own settings (theme, language, size, accessibility, messages) are taken from it,
 * so an edit takes effect; the rest (the shared ones, Play's, the saved PS4s) only where the app
 * has none yet, because the one it has may be newer (changed in another browser or on another
 * device).
 *
 * Nothing secret goes in: isSecretKey (lib/sharedPrefs).
 */
import { invoke } from "@tauri-apps/api/core";
import { isDesktopApp } from "../lib/desktop";
import { closeStorage, onStorageWrite, safeGetItem, safeRemoveItem, safeSetItem } from "../lib/safeStorage";
import { BACKUP_KEYS, RESTORED_KEY } from "../lib/settingsBackup";
import { isSecretKey, isSharedKey, readShared, SHARED, tellChanged, writeShared, type SharedSetting } from "../lib/sharedPrefs";
import { ACCESSIBILITY_STORAGE_KEY, parseAccessibility, useAccessibility, type Accessibility } from "./accessibility";
import { useConsolesStore, type SavedConsole } from "./consoles";
import { LANGUAGES, useLangStore } from "./lang";
import { cleanUiScale, SETTINGS_STORAGE_KEY, THEME_CHOICES, useSettings, type Settings } from "./settings";

const DEBOUNCE_MS = 300;
const CONSOLES_KEY = "ps4upload.consoles.v1";
const LANG_KEY = "ps4upload.lang";

export interface SettingsFile {
  theme?: string;
  lang?: string;
  ui_scale?: number;
  keep_awake?: boolean;
  notifications?: { messages?: boolean; system?: boolean; whats_new?: boolean };
  accessibility?: Partial<Accessibility>;
  /** The PS4 on show, and every saved one. */
  ps4_host?: string | null;
  consoles?: SavedConsole[];
  /** The settings shared with other browsers and devices, by their name there. */
  shared?: Record<string, string>;
  /** Every other setting, by its storage key (Play's are here). */
  more?: Record<string, string>;
}

/** Keys with a place of their own in the file. */
const NAMED = new Set([SETTINGS_STORAGE_KEY, ACCESSIBILITY_STORAGE_KEY, CONSOLES_KEY, LANG_KEY]);
/** The keys under `more`: what a backup file carries and nothing above does. */
const MORE_KEYS = BACKUP_KEYS.filter((k) => !NAMED.has(k) && !isSharedKey(k) && !isSecretKey(k));
const WATCHED = new Set([...NAMED, ...MORE_KEYS, ...SHARED.map((s) => s.key)]);

export function snapshot(): SettingsFile {
  const s = useSettings.getState();
  const { set: _set, ...accessibility } = useAccessibility.getState();
  const { consoles, selected } = useConsolesStore.getState();
  const shared: Record<string, string> = {};
  for (const x of SHARED) {
    const v = readShared(x);
    if (v !== null) shared[x.id] = v;
  }
  const more: Record<string, string> = {};
  for (const k of MORE_KEYS) {
    const v = safeGetItem(k);
    if (v !== null) more[k] = v;
  }
  return {
    theme: s.theme,
    lang: useLangStore.getState().lang,
    ui_scale: s.uiScale,
    keep_awake: s.keepAwake,
    notifications: { messages: s.toasts, system: s.systemNotify, whats_new: s.whatsNewNotice },
    accessibility,
    ps4_host: selected,
    consoles: consoles.map((c) => (c.name ? { addr: c.addr, name: c.name } : { addr: c.addr })),
    shared,
    more,
  };
}

let pending: ReturnType<typeof setTimeout> | null = null;
/** What the file holds, as far as this page knows: a write that changes nothing is skipped. */
let lastWritten: string | null = null;

let resetting = false;

async function persistNow(): Promise<void> {
  if (pending) clearTimeout(pending);
  pending = null;
  if (resetting) return;
  const config = snapshot();
  const text = JSON.stringify(config);
  if (text === lastWritten) return;
  try {
    await invoke("user_config_save", { config });
    lastWritten = text;
  } catch (e) {
    // Best effort: every setting is in localStorage all the same.
    console.warn("[settings-file]", e);
  }
}

/** Writes the file after every change of a setting (a burst of them is one write). */
export function startUserConfig(): () => void {
  if (!isDesktopApp()) return () => {};
  return onStorageWrite((key) => {
    if (!WATCHED.has(key)) return;
    if (pending) clearTimeout(pending);
    pending = setTimeout(() => void persistNow(), DEBOUNCE_MS);
  });
}

const isBool = (v: unknown): v is boolean => typeof v === "boolean";

/** Takes the file's settings into the app (see the top of this file). */
export function applySettingsFile(data: SettingsFile): void {
  // Looked up first: setting one thing stores the others at their defaults too.
  const unset = SHARED.filter((s) => readShared(s) === null);

  const s = useSettings.getState();
  const patch: Partial<Settings> = {};
  if (data.theme !== s.theme && (THEME_CHOICES as readonly unknown[]).includes(data.theme)) patch.theme = data.theme as Settings["theme"];
  if (typeof data.ui_scale === "number" && cleanUiScale(data.ui_scale) !== s.uiScale) patch.uiScale = cleanUiScale(data.ui_scale);
  if (isBool(data.keep_awake) && data.keep_awake !== s.keepAwake) patch.keepAwake = data.keep_awake;
  const n = data.notifications;
  if (isBool(n?.messages) && n.messages !== s.toasts) patch.toasts = n.messages;
  if (isBool(n?.system) && n.system !== s.systemNotify) patch.systemNotify = n.system;
  if (isBool(n?.whats_new) && n.whats_new !== s.whatsNewNotice) patch.whatsNewNotice = n.whats_new;
  if (Object.keys(patch).length) s.set(patch);

  const lang = LANGUAGES.find((l) => l.code === data.lang)?.code;
  if (lang && lang !== useLangStore.getState().lang) useLangStore.getState().setLang(lang);

  if (data.accessibility && typeof data.accessibility === "object") {
    const { set, ...now } = useAccessibility.getState();
    const next = parseAccessibility(JSON.stringify(data.accessibility), now);
    if (JSON.stringify(next) !== JSON.stringify(now)) set(next);
  }

  // The rest, only where the app has none.
  const took: SharedSetting[] = [];
  for (const x of unset) {
    const v = data.shared?.[x.id];
    if (typeof v !== "string") continue;
    writeShared(x, v);
    took.push(x);
  }
  tellChanged(took);
  for (const k of MORE_KEYS) {
    const v = data.more?.[k];
    if (typeof v === "string" && safeGetItem(k) === null) safeSetItem(k, v);
  }
  if (safeGetItem(CONSOLES_KEY) === null && Array.isArray(data.consoles)) {
    const list = data.consoles.filter((c) => !!c && typeof c.addr === "string" && c.addr !== "");
    if (list.length) {
      useConsolesStore.getState().replaceAll(list);
      if (list.some((c) => c.addr === data.ps4_host)) useConsolesStore.getState().select(data.ps4_host as string);
    }
  }
}

/** At the start: reads the file, then writes it as the app has the settings now. */
export async function hydrateFromUserConfig(): Promise<void> {
  if (!isDesktopApp()) return;
  // This start follows a settings restore: the file still holds the ones from before it.
  const restored = safeGetItem(RESTORED_KEY) !== null;
  if (restored) safeRemoveItem(RESTORED_KEY);
  else {
    try {
      const data = await invoke<SettingsFile | null>("user_config_load");
      if (data && typeof data === "object" && !Array.isArray(data)) applySettingsFile(data);
    } catch (e) {
      // Damaged (the app's shell keeps it beside as settings.json.bad) or not readable: the
      // settings the app has stand.
      console.warn("[settings-file]", e);
    }
  }
  await persistNow();
}

/** Deletes everything the app keeps on this device (its engine's data too), or in a browser what
 *  the browser keeps. The page is loaded again after. */
export async function resetAllAppData(): Promise<void> {
  // The settings file is not written again from what the page still holds.
  resetting = true;
  // Nor is the storage: what still runs (the sharing between devices) would fill it again.
  closeStorage();
  try {
    if (isDesktopApp()) await invoke("app_data_reset");
  } catch (e) {
    resetting = false;
    closeStorage(false);
    throw e;
  }
  try {
    window.localStorage.clear();
    window.sessionStorage.clear();
  } catch {
    // No storage to clear.
  }
}

/** Where the file is, to show in Settings; null in a browser. */
export async function userConfigPath(): Promise<string | null> {
  if (!isDesktopApp()) return null;
  try {
    return await invoke<string>("user_config_path_resolved");
  } catch {
    return null;
  }
}
