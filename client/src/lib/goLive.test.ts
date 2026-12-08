import { describe, expect, it, vi } from "vitest";

import { EngineError } from "../api/engine";
import { goLiveAdd, goLiveStart } from "../api/goLive";
import en from "../i18n/locales/en";
import { goLiveCodeText, goLiveErrorText } from "./errorText";
import {
  GOLIVE_CODE_KEYS,
  draftBody,
  draftProblem,
  emptyDraft,
  formatElapsed,
  formatKbps,
  formatRate,
  installPercent,
  isLive,
  liveFeedUrl,
  presetLabel,
  uploadNeededKbps,
  type FfmpegStatus,
  type LiveRun,
  type LiveSession,
} from "./goLive";

const session: LiveSession = { host: "10.0.0.9", codec: "h264", width: 1920, height: 1080, fps: 60, bitrate_kbps: 15000 };

/** A translator that shows the key and its params, so a test reads what was chosen. */
const tr = (key: string, vars?: Record<string, string | number>) =>
  vars ? `${key}(${Object.entries(vars).map(([k, v]) => `${k}=${v}`).join(",")})` : key;

describe("Go live's Add form", () => {
  it("needs a key for the sites, and a server for Kick", () => {
    expect(draftProblem({ ...emptyDraft("youtube") })).toBe("key_missing");
    expect(draftProblem({ ...emptyDraft("youtube"), key: "abcd-efgh-ijkl" })).toBeNull();
    expect(draftProblem({ ...emptyDraft("twitch"), key: "live_1 2" })).toBe("key_invalid");
    expect(draftProblem({ ...emptyDraft("twitch"), key: "rtmp://x/live_1" })).toBe("key_invalid");
    expect(draftProblem({ ...emptyDraft("twitch"), key: "a|bcd" })).toBe("key_invalid");
    // Facebook keys carry a query.
    expect(draftProblem({ ...emptyDraft("facebook"), key: "FB-1-0-Ab?s_bl=1&s_psm=1" })).toBeNull();
    expect(draftProblem({ ...emptyDraft("kick"), key: "sk_abc_123" })).toBe("server_missing");
    expect(draftProblem({ ...emptyDraft("kick"), key: "sk_abc_123", server: "rtmp://x/app" })).toBe("url_invalid");
    expect(
      draftProblem({ ...emptyDraft("kick"), key: "sk_abc_123", server: "rtmps://abc.global-contribute.live-video.net/app" }),
    ).toBeNull();
  });

  it("takes any rtmp, rtmps or srt server for Custom, the key optional", () => {
    expect(draftProblem({ ...emptyDraft("custom"), server: "" })).toBe("url_invalid");
    expect(draftProblem({ ...emptyDraft("custom"), server: "http://x/live" })).toBe("url_invalid");
    expect(draftProblem({ ...emptyDraft("custom"), server: "rtmp://192.168.1.5/live" })).toBeNull();
    expect(draftProblem({ ...emptyDraft("custom"), server: "srt://host:9000?latency=200" })).toBeNull();
    expect(draftProblem({ ...emptyDraft("custom"), server: "rtmp://h/live", key: "a b" })).toBe("key_invalid");
  });

  it("starts Twitch in test mode, and sends each site only what it takes", () => {
    expect(emptyDraft("twitch").bandwidth_test).toBe(true);
    expect(emptyDraft("youtube").bandwidth_test).toBe(false);
    expect(draftBody({ preset: "kick", key: " sk_1 ", server: "rtmps://k/app", label: "", bandwidth_test: false })).toEqual({
      preset: "kick",
      key: "sk_1",
      server: "rtmps://k/app",
    });
    expect(draftBody({ preset: "custom", key: "", server: "srt://h:9000", label: "Mine", bandwidth_test: true })).toEqual({
      preset: "custom",
      key: "",
      url: "srt://h:9000",
      label: "Mine",
    });
    expect(draftBody({ ...emptyDraft("twitch"), key: "live_x" })).toEqual({ preset: "twitch", key: "live_x", bandwidth_test: true });
  });
});

describe("Go live's numbers", () => {
  it("formats the LIVE chip's time and bitrate", () => {
    expect(formatElapsed(0)).toBe("0:00");
    expect(formatElapsed(75)).toBe("1:15");
    expect(formatElapsed(3600 + 62)).toBe("1:01:02");
    expect(formatKbps(6123)).toBe("6.1 Mbps");
    expect(formatKbps(850.4)).toBe("850 kbps");
    expect(formatKbps(NaN)).toBe("0 kbps");
    expect(formatRate(6123, 59.6)).toBe("6.1 Mbps · 60 fps");
  });

  it("estimates the upload needed per site", () => {
    expect(uploadNeededKbps(null, 1)).toBe(0);
    expect(uploadNeededKbps({ ...session, bitrate_kbps: 6000 }, 1)).toBe(Math.round(6160 * 1.2));
    expect(uploadNeededKbps({ ...session, bitrate_kbps: 6000 }, 2)).toBe(Math.round(6160 * 1.2 * 2));
  });

  it("is live until ended or failed", () => {
    const run = (phase: LiveRun["phase"]) => ({ phase }) as LiveRun;
    expect(isLive(null)).toBe(false);
    expect(["starting", "live", "reconnecting", "waiting_for_play", "stopping"].every((p) => isLive(run(p as LiveRun["phase"])))).toBe(true);
    expect(isLive(run("ended")) || isLive(run("failed"))).toBe(false);
  });

  it("shows the download's progress", () => {
    const f = (done: number, total: number) => ({ install: { done_bytes: done, total_bytes: total } }) as FfmpegStatus;
    expect(installPercent(f(0, 0))).toBe(0);
    expect(installPercent(f(50, 200))).toBe(25);
    expect(installPercent(f(300, 200))).toBe(100);
  });

  it("gives OBS the engine's live.ts, and names the sites", () => {
    expect(liveFeedUrl("http://127.0.0.1:19123/")).toBe("http://127.0.0.1:19123/api/ps4/rp/live.ts");
    expect(presetLabel("twitch", "Custom")).toBe("Twitch");
    expect(presetLabel("custom", "Eigener Server")).toBe("Eigener Server");
  });
});

describe("Go live's words", () => {
  it("has an English sentence for every code it words", () => {
    const keys = new Set(Object.values(GOLIVE_CODE_KEYS));
    expect([...keys].filter((k) => !(k in en))).toEqual([]);
  });

  it("words the engine's codes, naming the site, and keeps the engine's sentence as details", () => {
    expect(goLiveCodeText(tr, "rejected", "Twitch said no", "Twitch")).toBe(
      "golive_err_rejected(site=Twitch)\nerr_details(details=Twitch said no)",
    );
    expect(goLiveCodeText(tr, "no_session", "", "x")).toBe("golive_err_no_session(site=x)");
    // A code nobody words: the engine's own sentence.
    expect(goLiveCodeText(tr, "something_new", "The engine says so.", "x")).toBe("The engine says so.");
    expect(goLiveCodeText(tr, "something_new", "", "x")).toBe("err_request_failed");
  });

  it("words a refused call by its reason, and any other failure as usual", () => {
    const refused = new EngineError("http", "Streaming needs ffmpeg: download it first.", 412, "ffmpeg_missing");
    expect(goLiveErrorText(tr, refused, "x")).toContain("golive_err_ffmpeg_missing");
    const down = new EngineError("unreachable", "fetch failed");
    expect(goLiveErrorText(tr, down, "x")).not.toContain("golive_");
  });
});

describe("Go live's calls", () => {
  it("starts with saved destinations by id, never keys", async () => {
    const fetchImpl = vi.fn(async () => new Response(JSON.stringify({ ok: true, live: {} }), { status: 200 }));
    await goLiveStart(["twitch-abc123", "youtube-def456"], 160, { fetchImpl, baseUrl: "http://e" });
    const [url, init] = fetchImpl.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("http://e/api/stream/start");
    expect(JSON.parse(init.body as string)).toEqual({
      destinations: [{ key_id: "twitch-abc123" }, { key_id: "youtube-def456" }],
      audio_kbps: 160,
    });
  });

  it("adds a destination with only the fields its site takes", async () => {
    const fetchImpl = vi.fn(async () => new Response("{}", { status: 200 }));
    await goLiveAdd({ preset: "kick", key: " sk_1 ", server: "rtmps://k/app", label: "", bandwidth_test: false }, { fetchImpl, baseUrl: "http://e" });
    const [url, init] = fetchImpl.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("http://e/api/stream/destinations");
    expect(JSON.parse(init.body as string)).toEqual({ preset: "kick", key: "sk_1", server: "rtmps://k/app" });
  });

  it("turns a refusal into the engine's reason", async () => {
    const fetchImpl = vi.fn(
      async () => new Response(JSON.stringify({ error: "Already live: stop first.", reason: "already_live" }), { status: 409 }),
    );
    const e = await goLiveStart(["x"], 160, { fetchImpl, baseUrl: "http://e" }).catch((x: unknown) => x);
    expect(e).toBeInstanceOf(EngineError);
    expect((e as EngineError).reason).toBe("already_live");
    expect((e as EngineError).message).toBe("Already live: stop first.");
  });
});
