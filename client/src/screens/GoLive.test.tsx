import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("../state/lang", async (orig) => ({
  ...(await orig<typeof import("../state/lang")>()),
  useTr: () => (key: string, vars?: Record<string, string | number>) => (vars ? `${key} ${JSON.stringify(vars)}` : key),
}));

const { DestinationsCard, FfmpegCard, ObsCard, RunCard } = await import("./GoLive");
type Status = import("../lib/goLive").StreamStatus;
type Run = import("../lib/goLive").LiveRun;

const ffmpeg = (over: Partial<Status["ffmpeg"]> = {}): Status["ffmpeg"] => ({
  installed: false,
  version: "9.0.2",
  supported: true,
  needs_own: false,
  download_bytes: 28_000_000,
  install: { running: false, step: null, done_bytes: 0, total_bytes: 0, error: null, message: null },
  ...over,
});

const status = (over: Partial<Status> = {}): Status => ({
  ffmpeg: ffmpeg({ installed: true }),
  pipeline: "ffmpeg",
  session: { host: "192.0.2.9", codec: "h264", width: 1280, height: 720, fps: 60, bitrate_kbps: 10000 },
  presets: [],
  destinations: [
    {
      id: "twitch-1",
      preset: "twitch",
      label: "",
      server: "",
      bandwidth_test: true,
      enabled: true,
      key_hint: "…abcd",
      name: "Twitch",
      checks: [{ code: "bitrate", blocking: false, have: 10000, limit: 6000, message: "" }],
    },
  ],
  store_error: null,
  live: null,
  ...over,
});

const noop = async () => {};
/** The Go live button's opening tag. */
const goButton = (html: string) => {
  const at = html.indexOf("golive_go");
  return html.slice(html.lastIndexOf("<button", at), html.indexOf(">", html.lastIndexOf("<button", at)) + 1);
};
/** The markup, quotes as written. */
const render = (el: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(el).replace(/&quot;/g, '"');

describe("the ffmpeg card", () => {
  it("asks before the download, then shows its progress and why it failed", () => {
    const ask = render(<FfmpegCard status={status({ ffmpeg: ffmpeg() })} busy={false} onInstall={() => {}} />);
    expect(ask).toContain("golive_ffmpeg_ask");
    expect(ask).toContain('"mb":28');
    expect(ask).toContain("golive_ffmpeg_download");
    const going = render(
      <FfmpegCard
        status={status({ ffmpeg: ffmpeg({ install: { running: true, step: "downloading", done_bytes: 5, total_bytes: 10, error: null, message: null } }) })}
        busy={false}
        onInstall={() => {}}
      />,
    );
    expect(going).toContain('golive_ffmpeg_downloading {"pct":50}');
    const failed = render(
      <FfmpegCard
        status={status({ ffmpeg: ffmpeg({ install: { running: false, step: null, done_bytes: 0, total_bytes: 0, error: "checksum", message: "hash mismatch" } }) })}
        busy={false}
        onInstall={() => {}}
      />,
    );
    expect(failed).toContain("golive_err_checksum");
    const docker = render(<FfmpegCard status={status({ ffmpeg: ffmpeg({ needs_own: true, supported: false }) })} busy={false} onInstall={() => {}} />);
    expect(docker).toContain("golive_ffmpeg_needs_own");
  });
});

describe("the destinations", () => {
  it("lists a site by its key's end, never the key, with its limits and Twitch's test switch", () => {
    const html = render(<DestinationsCard status={status()} busy={false} running={false} custom="Custom" run={noop} />);
    expect(html).toContain("golive_use");
    expect(html).toContain("…abcd");
    expect(html).toContain("golive_check_bitrate");
    expect(html).toContain('"have":10,"limit":6');
    expect(html).toContain("golive_twitch_test");
    // A session, ffmpeg and a chosen site: Go live can start.
    expect(goButton(html)).not.toContain(" disabled=\"\"");
  });

  it("can't start without a session", () => {
    const html = render(<DestinationsCard status={status({ session: null })} busy={false} running={false} custom="Custom" run={noop} />);
    expect(goButton(html)).toContain(" disabled=\"\"");
  });
});

describe("the live run", () => {
  const run = (over: Partial<Run> = {}): Run => ({
    phase: "live",
    error: null,
    started_s: 70,
    live_s: 65,
    reconnects: 0,
    retry_in_s: null,
    kbps: 6100,
    fps: 60,
    upload_skips: 0,
    slow_upload: false,
    audio_kbps: 160,
    destinations: [{ id: "twitch-1", label: "", preset: "twitch", name: "Twitch", state: "live", error: null, bandwidth_test: true }],
    ...over,
  });

  it("says it is live, for how long, and at what rate", () => {
    const html = render(<RunCard run={run()} custom="Custom" busy={false} onStop={() => {}} />);
    expect(html).toContain("golive_state_live");
    expect(html).toContain("1:05");
    expect(html).toContain("6.1 Mbps · 60 fps");
    expect(html).toContain("golive_test_mode");
    expect(html).toContain("golive_stop");
  });

  it("names the site in a failure", () => {
    const html = render(
      <RunCard run={run({ phase: "failed", error: { code: "rejected", message: "refused" } })} custom="Custom" busy={false} onStop={() => {}} />,
    );
    expect(html).toContain('golive_err_rejected {"site":"Twitch"}');
    expect(html).not.toContain("golive_stop<");
  });
});

describe("the OBS card", () => {
  it("shows the engine's live feed address", () => {
    expect(render(<ObsCard />)).toContain("/api/ps4/rp/live.ts");
  });
});
