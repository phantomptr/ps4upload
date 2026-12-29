/**
 * This device stays awake while a job runs (a computer that went to sleep in the middle of a
 * long upload ended it), and all the time the app is open when the owner asks (Settings). On
 * Android the app is also told what runs, so it keeps going in the background with a
 * notification (src-tauri/src/bg_activity.rs).
 */
import { invoke } from "@tauri-apps/api/core";
import type { ActivityEntry } from "../lib/activity";
import { screenWakeSupported } from "../lib/androidScreenWake";
import { holdAwake, holdsComputerAwake } from "../lib/holdAwake";
import { isPhoneApp } from "../lib/pickedFiles";
import { isAndroid } from "../lib/platform";
import { subscribeLocaleLoaded } from "../i18n";
import { pollActivityNow, useActivity } from "./activity";
import { useInstallQueue } from "./installQueue";
import { tr, useLangStore } from "./lang";
import { useSettings } from "./settings";

type Tr = (key: string, vars?: Record<string, string | number>) => string;

/** What runs now in a person's words, or null when nothing does. A run of the engine's own does not
 *  count: the computer the engine is on stays awake for it by itself (keep_awake.rs), and a phone
 *  that only looks on need not. */
export function runningWords(entries: readonly ActivityEntry[], t: Tr): string | null {
  const running = entries.find((e) => e.outcome === "running" && !e.engineRun);
  return running ? [t(`activity_kind_${running.kind}`), running.label].filter(Boolean).join(": ") : null;
}

/** Whether this device can be kept awake at all. Linux without systemd cannot. */
export async function canKeepAwake(): Promise<boolean> {
  if (!holdsComputerAwake()) return screenWakeSupported();
  try {
    return await invoke<boolean>("keep_awake_supported");
  } catch {
    return false;
  }
}

/** The Android notification's words (src-tauri/src/bg_activity.rs, BgStrings). */
function sendStrings(): void {
  const strings = {
    uploading: tr("bg_uploading"),
    installing: tr("bg_installing"),
    working: tr("bg_working"),
    busy: tr("bg_busy"),
    jobs_running: tr("bg_jobs_running"),
    progress_of: tr("bg_progress_of"),
    channel: tr("bg_channel_progress"),
  };
  invoke("bg_strings", { strings }).catch(() => {});
}

/** How often the Android app is told again that something runs (it forgets after 5 minutes). */
const SAY_AGAIN_MS = 60_000;

let started = false;

export function startKeepAwake(): void {
  if (started || typeof window === "undefined") return;
  started = true;

  let said: string | null = null;
  let again: ReturnType<typeof setInterval> | undefined;
  const background = isPhoneApp() && isAndroid();
  const say = () => void invoke("bg_work_hold", { words: said }).catch(() => {});

  const look = () => {
    const words = runningWords(useActivity.getState().entries, tr);
    holdAwake("jobs", words !== null);
    if (!background || words === said) return;
    said = words;
    say();
    clearInterval(again);
    if (words !== null) again = setInterval(say, SAY_AGAIN_MS);
  };
  useActivity.subscribe(look);
  look();

  const own = () => holdAwake("owner", useSettings.getState().keepAwake);
  useSettings.subscribe(own);
  own();

  if (!background) return;
  sendStrings();
  // A language's words arrive a moment after it is picked.
  useLangStore.subscribe(sendStrings);
  subscribeLocaleLoaded(sendStrings);
  // A hidden page's timers are slow: the app says when a job ended, so what ended is noted (and
  // its notification shown) at once.
  void import("@tauri-apps/api/event")
    .then(({ listen }) =>
      listen("bg-job-ended", () => {
        pollActivityNow();
        void useInstallQueue.getState().refresh();
      }),
    )
    .catch(() => {});
}
