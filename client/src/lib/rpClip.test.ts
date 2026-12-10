import { describe, expect, it } from "vitest";
import { clipClock, clipName, recorderType } from "./rpClip";

describe("clip recording", () => {
  it("picks MP4 where it is recorded, else WebM, else nothing", () => {
    expect(recorderType(() => true)).toEqual({ mime: "video/mp4;codecs=avc1,mp4a.40.2", ext: "mp4" });
    expect(recorderType((m) => m.startsWith("video/webm"))).toEqual({ mime: "video/webm;codecs=vp9,opus", ext: "webm" });
    expect(recorderType(() => false)).toBeNull();
    // A check that throws is not a yes.
    expect(
      recorderType((m) => {
        if (m.startsWith("video/mp4")) throw new Error("no");
        return m === "video/webm";
      }),
    ).toEqual({ mime: "video/webm", ext: "webm" });
  });

  it("shows the running time as m:ss or h:mm:ss", () => {
    expect(clipClock(0)).toBe("0:00");
    expect(clipClock(65_400)).toBe("1:05");
    expect(clipClock(3_725_000)).toBe("1:02:05");
    expect(clipClock(-5)).toBe("0:00");
  });

  it("names the clip by when it started", () => {
    expect(clipName(new Date("2026-12-09T10:11:12.345Z"), "webm")).toBe("ps4-remote-play-2026-12-09T10-11-12.webm");
  });
});
