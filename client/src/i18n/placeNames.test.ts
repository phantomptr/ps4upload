import { describe, expect, it } from "vitest";

import en from "./locales/en";

// Messages that send people to a screen, tab or button must name one that is there. An error said
// "Continue it on the Transfers page" long after that page had become Activity & Logs.

const LOCALES = import.meta.glob<Record<string, string>>("./locales/*.ts", { eager: true, import: "default" });

/** Headings inside Activity & Logs that no longer show as a page or a tab. */
const GONE = new Set(["nav_transfers", "nav_activity"]);

/** Every label: a short text. "Back to {c} °C" and the like don't name anything. */
const LABELS = new Set(
  Object.entries(en)
    .filter(([key, v]) => !GONE.has(key) && v.length < 60 && !v.includes("{"))
    .map(([, v]) => v.replace(/[.…:]+$/, "")),
);

/** Names of the PS4's own menus and of other systems' and sites', which are not ours to look up. */
const NOT_OURS = new Set([
  // PS4
  "Account Management", "Add Bookmark", "Add Device", "Add User", "Date and Time", "Downloads", "Enable Remote Play",
  "Internet Browser", "Network", "New User", "OPTIONS", "Play quickly", "Power", "Power Save Settings", "Restore",
  "Remote Play Connection Settings", "Set Features Available in Rest Mode", "Sign Out", "Switch User",
  "View Connection Status", "Log out", "your profile", "PS button",
  // Windows, macOS, iOS, Android
  "Apps", "Audio Output", "Chrome", "Connect to Server", "File Explorer", "File Sharing", "Finder", "General",
  "Local Network", "Map network drive", "Permissions", "Photos", "Privacy & Security", "Properties", "Sharing", "Sound",
  "System Settings",
  // OBS and the streaming sites
  "+", "Create", "Create live video", "Edit Channel", "Facebook Live Producer", "Go live", "Integrations",
  "Kick Dashboard", "Media Source", "Output", "Sources", "Stream", "Stream URL & Key", "Streaming software",
  "Twitch Creator Dashboard", "Webhooks", "YouTube Studio",
  // AI apps
  "Developer", "Edit Config",
  // The app itself
  "PS4Upload", "Minion",
]);

const known = (name: string) => LABELS.has(name) || NOT_OURS.has(name);

/** Long help pages also show menus of many other systems. */
const SKIP = /^(faq_|collection\.sort\.)/;

describe("the screens, tabs and buttons messages name", () => {
  it("exist, for every path like “Settings › Uploads”", () => {
    const unknown: string[] = [];
    for (const [key, text] of Object.entries(en)) {
      if (SKIP.test(key)) continue;
      for (const line of text.split(/[.;(),:\n“”"]/)) {
        if (!/[→›]/.test(line)) continue;
        const parts = line.split(/[→›]/).map((p) => p.trim());
        parts.forEach((part, i) => {
          const words = part.split(/\s+/);
          // In lower case it is a thing in a chain ("loader → patches"), not a name.
          if (!part || (words.length === 1 && /^[a-z]/.test(part)) || /^\{\w+\}|\{\w+\}$/.test(part)) return;
          // The first part ends with the name, and the last one starts with it.
          const names = words.map((_, n) => (i === 0 ? words.slice(n) : words.slice(0, n + 1)).join(" "));
          if (!names.some(known)) unknown.push(`${key}: ${part}`);
        });
      }
    }
    expect(unknown).toEqual([]);
  });

  it("exist, for every “the … page” and “the … screen”", () => {
    const unknown: string[] = [];
    for (const [key, text] of Object.entries(en)) {
      if (SKIP.test(key)) continue;
      for (const m of text.matchAll(/\bthe ((?:[A-Z][\w-]*|&)(?: (?:[A-Z][\w-]*|&))*) (?:page|screen|tab)\b/g)) if (!known(m[1]) && m[1] !== "PS4") unknown.push(`${key}: ${m[1]}`);
    }
    expect(unknown).toEqual([]);
  });

  it("have their own name in every language", () => {
    const NAMED: Record<string, string[]> = {
      err_unfinished_there: ["activity_logs_title", "nav_cleanup"],
      err_helper_busy: ["activity_logs_title"],
      helper_stop_busy: ["activity_logs_title"],
      mkpkg_busy: ["activity_logs_title"],
      receive_started: ["activity_logs_title"],
      copyto_started: ["activity_logs_title"],
      saves_copy_started: ["activity_logs_title"],
      saves_usb_copy_started: ["activity_logs_title"],
      saves_usb_restore_started: ["activity_logs_title"],
      ask_backup_started: ["activity_logs_title"],
      payload_cat_np_fake_signin: ["nav_users", "np_title"],
      err_helper_not_running: ["nav_connection"],
      err_unsupported: ["nav_connection"],
      err_experimental_off: ["nav_settings", "experimental_title"],
      err_archive_passwords_full: ["nav_settings", "settings_group_uploads"],
      archive_pw_remember_hint: ["nav_settings", "settings_group_uploads"],
    };
    const wrong: string[] = [];
    expect(Object.keys(LOCALES)).toHaveLength(21);
    for (const [lang, texts] of Object.entries(LOCALES))
      for (const [key, labels] of Object.entries(NAMED))
        for (const label of labels) if (!texts[key].toLowerCase().includes(texts[label].toLowerCase())) wrong.push(`${lang} ${key}: ${texts[label]}`);
    expect(wrong).toEqual([]);
  });
});
