/** A registry value as text for the compare list (pure; lib/registry.test.ts). */
export function registryValueText(entry: Record<string, unknown> | null | undefined): string {
  if (!entry) return "—";
  if (entry.redacted === true) return `#${typeof entry.hash === "string" ? entry.hash : "?"}`;
  if (typeof entry.value === "number") return String(entry.value);
  if (typeof entry.value === "string") return JSON.stringify(entry.value);
  if (typeof entry.hex === "string") {
    const hex = entry.hex;
    return hex.length > 32 ? `${hex.slice(0, 32)}…` : hex;
  }
  return "?";
}
