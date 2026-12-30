import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { installStorage } from "../../test-utils/storage";

const invoke = vi.fn(async (..._args: unknown[]) => null);
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import { setUpdateSource, updateSource } from "../../lib/updateSource";
import { UpdateSourceLine, UpdateSourceSetting } from "./UpdateSource";

const MIRRORS = ["sourceforge"];
const setting = (mirrors = MIRRORS, prerelease = false) =>
  renderToStaticMarkup(<UpdateSourceSetting mirrors={mirrors} prerelease={prerelease} />);
const line = (source?: string, mirrors = MIRRORS, prerelease = false) =>
  renderToStaticMarkup(<UpdateSourceLine mirrors={mirrors} source={source} prerelease={prerelease} />);

describe("Update from", () => {
  beforeEach(() => {
    installStorage();
    invoke.mockClear();
  });

  it("isn't there when the app has only GitHub", () => {
    expect(setting([])).toBe("");
    expect(line("github", [])).toBe("");
  });

  it("offers Automatic, GitHub and the app's mirrors, and starts with Automatic", () => {
    const html = setting();
    expect([...html.matchAll(/<option[^>]*>([^<]+)</g)].map((m) => m[1])).toEqual(["Automatic", "GitHub", "SourceForge"]);
    expect(html).toMatch(/<option value="auto" selected/);
  });

  it("keeps the choice, and shows Automatic for a place the app doesn't have", () => {
    setUpdateSource("sourceforge");
    expect(setting()).toMatch(/<option value="sourceforge" selected/);
    setUpdateSource("https://evil.example");
    expect(setting()).toMatch(/<option value="auto" selected/);
    expect(line("github")).toContain("From GitHub<");
  });

  it("says where an update comes from, and when that isn't the chosen place", () => {
    expect(line("sourceforge")).toContain("From SourceForge<");
    setUpdateSource("sourceforge");
    expect(line("sourceforge")).toContain("From SourceForge<");
    expect(line("github")).toContain("From GitHub: SourceForge doesn&#x27;t have this version");
    expect(line(undefined)).toBe("");
  });

  it("has nothing to choose for pre-releases: they come from GitHub", () => {
    setUpdateSource("sourceforge");
    const html = setting(MIRRORS, true);
    expect(html).toContain("disabled");
    expect(html).toContain("Pre-release versions come from GitHub only.");
    expect(line("github", MIRRORS, true)).toContain("From GitHub<");
    expect(updateSource()).toBe("sourceforge");
  });

  it("goes with every check and download", async () => {
    const api = await import("../../api/update");
    setUpdateSource("sourceforge");
    await api.updateCheck("stable");
    await api.updateDownload("u", "f", "s");
    await api.updateDownloadApk("u", "f", "s");
    expect(invoke.mock.calls.map(([cmd, args]) => [cmd, (args as { source: string }).source])).toEqual([
      ["update_check", "sourceforge"],
      ["update_download", "sourceforge"],
      ["update_download_apk", "sourceforge"],
    ]);
  });
});
