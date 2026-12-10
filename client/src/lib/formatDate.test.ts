import { describe, expect, it } from "vitest";
import { formatAgo, formatDate, formatNumber, relativeAge } from "./formatDate";

const AT = new Date(2026, 9, 9, 15, 4, 5).getTime();

describe("formatDate", () => {
  it("uses the app's language, not the computer's", () => {
    expect(formatDate(AT, "date", "de")).toBe("9. Okt. 2026");
    expect(formatDate(AT, "date", "en")).toBe("Oct 9, 2026");
    expect(formatDate(AT, "time-short", "en")).toMatch(/^3:04\sPM$/);
    expect(formatDate(AT, "datetime", "ja")).toContain("2026");
  });

  it("an unknown language falls back; a bad date is empty", () => {
    expect(formatDate(AT, "date", "zz-bogus")).not.toBe("");
    expect(formatDate(Number.NaN)).toBe("");
  });

  it("counts in the app's language", () => {
    expect(formatNumber(1234567, "de")).toBe("1.234.567");
    expect(formatNumber(1234567, "en")).toBe("1,234,567");
  });
});

describe("formatAgo", () => {
  const now = AT + 1000;
  it("now, minutes, hours, yesterday; the date after a week", () => {
    expect(formatAgo(AT, "en", now)).toBe("now");
    expect(formatAgo(AT - 5 * 60_000, "en", now)).toBe("5 minutes ago");
    expect(formatAgo(AT - 3 * 3_600_000, "en", now)).toBe("3 hours ago");
    expect(formatAgo(AT - 86_400_000, "en", now)).toBe("yesterday");
    expect(formatAgo(AT - 8 * 86_400_000, "en", now)).toBe("Oct 1, 2026");
    expect(formatAgo(AT - 5 * 60_000, "de", now)).toBe("vor 5 Minuten");
    expect(formatAgo(0, "en", now)).toBe("");
  });

  it("relativeAge picks the biggest whole unit", () => {
    expect(relativeAge(57 * 86400, "en")).toBe("57 days ago");
    expect(relativeAge(30, "en")).toBe("30 seconds ago");
  });
});
