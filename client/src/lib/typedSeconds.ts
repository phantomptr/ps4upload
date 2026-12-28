/** The engine takes no more. */
const MAX_HOURS = 100_000;

/** Hours and minutes as typed, in seconds; null when they are no play time. One empty field is 0, not both. */
export function typedSeconds(hours: string, minutes: string): number | null {
  const [h, m] = [hours.trim(), minutes.trim()];
  if ((!h && !m) || !/^\d*$/.test(h) || !/^\d*$/.test(m) || Number(m) > 59) return null;
  const secs = Number(h) * 3600 + Number(m) * 60;
  return secs <= MAX_HOURS * 3600 ? secs : null;
}
