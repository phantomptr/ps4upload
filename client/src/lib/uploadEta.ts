import { tr } from "../state/lang";

/**
 * Upload time estimates: how long a transfer to the PS4 will take before it starts, and the
 * "about 3 min left" wording every progress line uses (components/RateFigures).
 *
 * The estimate is informative, not a promise: the PS4's drive, the network and this computer's
 * disk all move it. Its job is to set expectations so nobody quits a long upload halfway thinking
 * it hung.
 */

/** Speed assumed before this PS4 has been measured. Wired PS4s write well under gigabit; Wi-Fi
 *  is slower still. The first real upload replaces it. */
export const DEFAULT_THROUGHPUT_MIBPS = 40;
/** Per-file cost after the bytes arrive (creating and closing each file on the PS4's drive). */
export const DEFAULT_COMMIT_MS_PER_FILE = 10;

export interface UploadEta {
  /** Seconds for the bytes on the wire. */
  transferSeconds: number;
  /** Seconds for the per-file work after the bytes arrive. */
  commitSeconds: number;
  /** The two together. */
  totalSeconds: number;
  /** Either figure used a default rather than a measured one. */
  usedDefaults: boolean;
  /** No measured speed for this PS4 yet (the first upload to it). */
  throughputDefaulted: boolean;
}

export interface UploadEtaInput {
  fileCount: number;
  totalBytes: number;
  /** Speed of the last upload to this PS4, MiB/s. Default when missing or not a number. */
  throughputMibps?: number;
  /** Per-file cost measured on this PS4, ms. Default when missing or not a number. */
  commitMsPerFile?: number;
}

/** The two-part estimate. Negative inputs count as zero; a non-finite measurement uses the
 *  default for that figure only. */
export function computeUploadEta(input: UploadEtaInput): UploadEta {
  const files = Math.max(0, input.fileCount);
  const bytes = Math.max(0, input.totalBytes);
  const throughputDefaulted = !isPositiveFinite(input.throughputMibps);
  const throughput = throughputDefaulted ? DEFAULT_THROUGHPUT_MIBPS : input.throughputMibps!;
  const commitMs = isPositiveFinite(input.commitMsPerFile) ? input.commitMsPerFile! : DEFAULT_COMMIT_MS_PER_FILE;
  const transferSeconds = bytes === 0 ? 0 : bytes / 1024 / 1024 / throughput;
  const commitSeconds = (files * commitMs) / 1000;
  return {
    transferSeconds,
    commitSeconds,
    totalSeconds: transferSeconds + commitSeconds,
    usedDefaults: throughputDefaulted || !isPositiveFinite(input.commitMsPerFile),
    throughputDefaulted,
  };
}

function isPositiveFinite(n: number | undefined): boolean {
  return typeof n === "number" && Number.isFinite(n) && n > 0;
}

/** A time left in words, rounded the way an estimate deserves:
 *
 *   < 60 s   → "30 sec"
 *   < 60 min → "12 min"
 *   < 24 h   → "1 h 23 min"
 *   else     → "26 h"
 *
 *  Past a minute it rounds to the minute: "12 min 34 sec" claims a precision the estimate does
 *  not have. "—" for a value that is not a time. */
export function formatEtaSeconds(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "—";
  if (seconds < 60) return tr("eta_sec", { n: Math.round(seconds) });
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return tr("eta_min", { n: minutes });
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours < 24 && rest !== 0) return tr("eta_h_min", { h: hours, m: rest });
  return tr("eta_h", { n: hours });
}
