/**
 * "Something wrong?" on a game's page: the usual reasons a game does not show on the PS4's home
 * screen or does not start, each one OK, a problem, or not known. Pure: what it decides from is
 * read by the card (screens/GameHub/GameDoctorCard.tsx). lib/gameDoctor.test.ts covers it.
 */
import type { CollectionTitle } from "../api/collection";
import type { HealthFinding, Volume } from "../api/engine";
import { firmwareTooOld } from "./packageInfo";

export type DoctorStatus = "pass" | "problem" | "unknown";

export interface DoctorCheck {
  id: "database" | "files" | "firmware" | "free_space";
  status: DoctorStatus;
  /** The sentence that says what was found. */
  key: string;
  params?: Record<string, string>;
}

export interface DoctorFacts {
  titleId: string;
  /** The titles the PS4's home screen lists; null when it could not be read. */
  listed: ReadonlySet<string> | null;
  /** What the games check found; null when it could not be read. */
  findings: readonly HealthFinding[] | null;
  /** null when they could not be read. */
  volumes: readonly Volume[] | null;
  firmware?: string;
  /** The game as the Collection has it. */
  title: Pick<CollectionTitle, "copies" | "installed">;
}

const GB = 1e9;
/** Below this a game can't write its save. */
const FULL = GB;
/** Below this it is low: how much a game needs is not known. */
const LOW = 10 * GB;

export function doctorChecks(f: DoctorFacts): DoctorCheck[] {
  const fw = firmware(f);
  return [database(f), files(f), ...(fw ? [fw] : []), freeSpace(f)];
}

/** The first problem, which is the likely reason. */
export function firstProblem(checks: readonly DoctorCheck[]): DoctorCheck | undefined {
  return checks.find((c) => c.status === "problem");
}

function database(f: DoctorFacts): DoctorCheck {
  const id = "database";
  if (!f.listed) return { id, status: "unknown", key: "preflight_games_unknown" };
  if (f.listed.has(f.titleId)) return { id, status: "pass", key: "library_badge_on_ps4" };
  const there = f.findings?.some((x) => x.kind === "missing_from_home" && x.titleId === f.titleId);
  return there
    ? { id, status: "problem", key: "missing_fix" }
    : { id, status: "problem", key: "collection_not_on_ps4" };
}

function files(f: DoctorFacts): DoctorCheck {
  const id = "files";
  if (!f.findings) return { id, status: "unknown", key: "pkg_details_unknown" };
  const broken = f.findings.find((x) => x.kind === "broken_entry" && x.titleId === f.titleId);
  if (broken) return { id, status: "problem", key: broken.fix ? "gamecheck_broken" : "gamecheck_drive" };
  if (f.findings.some((x) => x.kind === "orphan_patch" && x.titleId === f.titleId))
    return { id, status: "problem", key: "gamecheck_patch" };
  if (f.listed && !f.listed.has(f.titleId) && !f.findings.some((x) => x.titleId === f.titleId))
    return { id, status: "unknown", key: "pkg_details_unknown" };
  return { id, status: "pass", key: "gamecheck_none" };
}

/** Only a problem is worth a line: what it was installed from is here for few games. */
function firmware(f: DoctorFacts): DoctorCheck | null {
  const version = f.title.installed?.version;
  const same = f.title.copies.filter((c) => (c.kind === "game" || c.kind === "update") && c.systemVer && c.version === version);
  if (same.length === 0 || !f.firmware || same.some((c) => firmwareTooOld(c.systemVer, f.firmware) !== true)) return null;
  return { id: "firmware", status: "problem", key: "pkg_warn_firmware", params: { required: same[0].systemVer, firmware: f.firmware } };
}

function freeSpace(f: DoctorFacts): DoctorCheck {
  const id = "free_space";
  const v = f.volumes?.find((x) => x.path === "/user") ?? f.volumes?.find((x) => x.path === "/data");
  if (!v) return { id, status: "unknown", key: "health_space_unknown" };
  if (v.free < FULL) return { id, status: "problem", key: "health_space_low" };
  if (v.free < LOW) return { id, status: "unknown", key: "health_space_low" };
  return { id, status: "pass", key: "health_space_ok" };
}
