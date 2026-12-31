import { beforeEach, describe, expect, it } from "vitest";
import capabilities from "../../src-tauri/capabilities/default.json?raw";
import catalog from "../../../engine/crates/ps4upload-engine/src/payload_catalog.rs?raw";
import { AGENTS } from "../screens/McpApi/model";
import { CLOUD_KEY_GUIDE, CLOUD_SIGN_IN_PAGES } from "./cloudDrives";
import { useToasts } from "../state/toasts";
import { DISCORD_URL, GITHUB_URL, KOFI_URL, SITE_URL, X_URL } from "./support";

const RELEASES_URL = "https://github.com/phantomptr/ps4upload/releases";
import { openLink } from "./webLink";

/** The pages the app's opener may open (a `*` stands for anything, as the plugin reads it). */
function allowed(): RegExp[] {
  const caps = JSON.parse(capabilities) as { permissions: Array<string | { identifier: string; allow: { url: string }[] }> };
  const opener = caps.permissions.find((p) => typeof p === "object" && p.identifier === "opener:allow-open-url");
  if (!opener || typeof opener === "string") throw new Error("no opener scope");
  return opener.allow.map(
    (a) => new RegExp(`^${a.url.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*")}$`),
  );
}
const opens = (url: string) => allowed().some((re) => re.test(url));

describe("the pages the app may open", () => {
  it("has the project's own pages", () => {
    for (const url of [
      SITE_URL,
      `${SITE_URL}/join/?room=abc`,
      `${SITE_URL}/rooms/`,
      GITHUB_URL,
      `${GITHUB_URL}/issues`,
      `${GITHUB_URL}/blob/main/CHANGELOG.md`,
      RELEASES_URL,
      `${RELEASES_URL}/tag/v0.0.7`,
      DISCORD_URL,
      KOFI_URL,
      X_URL,
      // Tailscale: the sign-in link the engine hands over, and the page that lists devices.
      "https://login.tailscale.com/a/0123456789abcd",
      "https://login.tailscale.com/admin/machines",
      // Minion on a PS4 that lets other devices in (Settings › This PS4 › Minion, Open here).
      "http://192.168.1.50:9133/",
    ]) {
      expect(opens(url), url).toBe(true);
    }
  });

  it("has every Library payload's project page and its releases", () => {
    const pages = [...catalog.matchAll(/^\s*homepage: "([^"]+)",$/gm)].map((m) => m[1]);
    expect(pages.length).toBeGreaterThan(5);
    for (const page of pages) {
      expect(opens(page), page).toBe(true);
      expect(opens(`${page}/releases`), `${page}/releases`).toBe(true);
    }
  });

  it("has the page of every agent that can be set up", () => {
    for (const a of AGENTS) expect(opens(a.installUrl), a.installUrl).toBe(true);
  });

  it("has the cloud drives' own sign-in pages, and where the way to a key is described", () => {
    for (const url of [...CLOUD_SIGN_IN_PAGES, CLOUD_KEY_GUIDE]) expect(opens(url), url).toBe(true);
    expect(opens("https://accounts.google.com.example.com/")).toBe(false);
  });

  it("has nothing else", () => {
    expect(opens("https://example.com/")).toBe(false);
    expect(opens("https://github.com/someone/else")).toBe(false);
    expect(opens("https://github.com/phantomptr/ps4upload-evil")).toBe(false);
    expect(opens("https://ps4upload.phantomptr.com.example.com/")).toBe(false);
  });
});

describe("openLink", () => {
  beforeEach(() => useToasts.setState({ toasts: [] }));
  const texts = () => useToasts.getState().toasts.map((t) => t.text);

  it("says nothing when the page opened", async () => {
    const seen: string[] = [];
    await openLink(
      "https://github.com/phantomptr/ps4upload",
      async (u) => void seen.push(u),
      async () => {
        throw new Error("not asked for");
      },
    );
    expect(seen).toEqual(["https://github.com/phantomptr/ps4upload"]);
    expect(texts()).toEqual([]);
  });

  it("copies a link the app may not open, and says so with the address", async () => {
    const copied: string[] = [];
    await openLink(
      "https://git.example.org/me/payload",
      async () => {
        throw new Error("not allowed");
      },
      async (t) => void copied.push(t),
    );
    expect(copied).toEqual(["https://git.example.org/me/payload"]);
    expect(texts()).toHaveLength(1);
    expect(texts()[0]).toContain("https://git.example.org/me/payload");
    expect(texts()[0]).toMatch(/copied/i);
  });

  it("shows the address when it can't be copied either", async () => {
    const fail = async () => {
      throw new Error("no");
    };
    await openLink("https://git.example.org/me/payload", fail, fail);
    expect(texts()).toHaveLength(1);
    expect(texts()[0]).toContain("https://git.example.org/me/payload");
    expect(texts()[0]).not.toMatch(/copied/i);
  });
});
