/**
 * A package's details in words: the firmware it needs against the PS4's, and what the details
 * panel warns about. Pure; lib/packageInfo.test.ts covers it.
 */
import type { PackageDetails } from "../api/engine";

/** "9.00" → [9, 0], "11.02" → [11, 2]; null when it isn't a firmware number. */
export function parseFirmware(v: string | undefined): [number, number] | null {
  const m = /^\s*(\d{1,2})\.(\d{1,2})\s*$/.exec(v ?? "");
  return m ? [Number(m[1]), Number(m[2])] : null;
}

/** The PS4's firmware is older than what the package needs: true or false, or null when either
 *  isn't known. */
export function firmwareTooOld(required: string, ps4Firmware: string | undefined): boolean | null {
  const need = parseFirmware(required);
  const have = parseFirmware(ps4Firmware);
  if (!need || !have) return null;
  return have[0] < need[0] || (have[0] === need[0] && have[1] < need[1]);
}

export interface PackageNote {
  key: string;
  tone: "warn" | "info";
  params?: Record<string, string>;
}

/** What the details panel says about a package: warnings first (it can't be installed as it is),
 *  then how it stands on the PS4. */
export function packageNotes(d: PackageDetails, ps4Firmware?: string): PackageNote[] {
  const out: PackageNote[] = [];
  if (!d.contentType) out.push({ key: "pkg_warn_not_installable", tone: "warn" });
  if (firmwareTooOld(d.systemVer, ps4Firmware)) {
    out.push({
      key: "pkg_warn_firmware",
      tone: "warn",
      params: { required: d.systemVer, firmware: ps4Firmware ?? "" },
    });
  }
  switch (d.onPs4) {
    case "needs_game":
      out.push({ key: d.kind === "addon" ? "pkg_warn_needs_game_addon" : "pkg_warn_needs_game_update", tone: "warn" });
      break;
    case "installed":
      out.push({ key: d.kind === "addon" ? "pkg_note_addon_installed" : "pkg_note_installed", tone: "info" });
      break;
    case "older_or_same":
      out.push({ key: "pkg_note_has_newer", tone: "info", params: { version: d.installedVersion } });
      break;
    case "newer":
      out.push(
        d.installedVersion
          ? { key: "pkg_note_newer_than", tone: "info", params: { version: d.installedVersion } }
          : { key: "library_badge_newer", tone: "info" },
      );
      break;
    case "not_installed":
      out.push({ key: "library_badge_not_on_ps4", tone: "info" });
      break;
  }
  return out;
}
