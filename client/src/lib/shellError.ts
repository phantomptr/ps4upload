/**
 * Failures the app's own (Rust) side reports as a code and the facts that go with it
 * (`{"code":"update_http","status":503}`, src-tauri/src/commands/shell_error.rs): here they become
 * words, in the user's language. Any other text is shown as it is.
 */
type Tr = (key: string, vars?: Record<string, string | number>) => string;

interface Coded extends Record<string, unknown> {
  code: string;
}

function parse(raw: string): Coded | null {
  if (!raw.startsWith('{"')) return null;
  try {
    const v: unknown = JSON.parse(raw);
    if (v && typeof v === "object" && typeof (v as Coded).code === "string") return v as Coded;
  } catch {
    // A message that happens to start like JSON.
  }
  return null;
}

/** The code of a coded failure, or null. */
export function shellErrorCode(raw: string): string | null {
  return parse(raw)?.code ?? null;
}

const SIMPLE: ReadonlySet<string> = new Set([
  "no_bundle",
  "unsafe_url",
  "bad_name",
  "bad_checksum",
  "no_checksum",
  "no_signature",
  "bad_signature",
  "too_large",
  "interrupted",
  "checksum",
  "no_manifest",
  "bad_manifest",
  "busy",
  "not_apk",
  "cancelled",
  "cannot_self_install",
]);

const word = (v: unknown): string => (typeof v === "string" ? v : typeof v === "number" ? String(v) : "");

export function shellErrorText(raw: string, tr: Tr): string {
  const e = parse(raw);
  if (!e || !e.code.startsWith("update_")) return raw;
  const name = e.code.slice("update_".length);
  if (SIMPLE.has(name)) return tr(`update_err_${name}`);
  switch (name) {
    case "not_downloaded":
      return tr("update_apk_not_downloaded");
    case "installing":
      return tr("update_finishing_title");
    case "http":
      return tr("update_err_http", { status: word(e.status) });
    case "rate_limited":
      return typeof e.reset_at === "number" && e.reset_at > 0
        ? tr("update_err_rate_limited", { time: new Date(e.reset_at * 1000).toLocaleTimeString() })
        : tr("update_err_rate_limited_later");
    case "network":
    case "disk":
      return tr(`update_err_${name}`, { detail: word(e.detail) });
    default:
      return raw;
  }
}
