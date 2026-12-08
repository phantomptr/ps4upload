import { describe, expect, it } from "vitest";
import { formatBytes, formatDuration, formatSpeed, percent, secondsLeft } from "./format";

describe("formatBytes", () => {
  it.each([
    [0, "0 B"],
    [1023, "1023 B"],
    [1024, "1.00 KiB"],
    [1536, "1.50 KiB"],
    [10 * 1024 * 1024, "10.0 MiB"],
    [150 * 1024 ** 3, "150 GiB"],
    [3 * 1024 ** 4, "3.00 TiB"],
    [2048 * 1024 ** 4, "2048 TiB"],
    [-1, "—"],
    [Number.NaN, "—"],
  ])("%s → %s", (n, s) => expect(formatBytes(n)).toBe(s));
});

describe("formatSpeed", () => {
  it("bytes per second, or a dash before anything is measured", () => {
    expect(formatSpeed(12.5 * 1024 * 1024)).toBe("12.5 MiB/s");
    expect(formatSpeed(0)).toBe("—");
    expect(formatSpeed(Number.POSITIVE_INFINITY)).toBe("—");
  });
});

describe("percent / time left", () => {
  it("clamps and floors", () => {
    expect(percent(1, 3)).toBe(33);
    expect(percent(5, 0)).toBe(0);
    expect(percent(20, 10)).toBe(100);
  });
  it("time left only with a speed and something left", () => {
    expect(secondsLeft(0, 100, 10)).toBe(10);
    expect(secondsLeft(100, 100, 10)).toBeNull();
    expect(secondsLeft(0, 100, 0)).toBeNull();
    expect(formatDuration(9)).toBe("0:09");
    expect(formatDuration(247)).toBe("4:07");
    expect(formatDuration(3909)).toBe("1:05:09");
  });
});
