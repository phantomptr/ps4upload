import { describe, expect, it } from "vitest";
import type { CloudService, SourceForm } from "../api/engine";
import { formReady, serverStatus, shownStatus } from "./Sources";

const failed = (reason: string, error: string) => ({ ok: false, error, reason, hint: "", hostKey: "" });

describe("a server's dot", () => {
  it("goes by the reason, never by words the text happens to hold", () => {
    expect(serverStatus({ ...failed("", ""), ok: true })).toBe("reachable");
    // The names of the server and of a folder.
    expect(serverStatus(failed("source_unreachable", "Can't reach design-nas:22: timed out"))).toBe("offline");
    expect(serverStatus(failed("source_error", "SMB permission denied: /logins"))).toBe("reachable");
    expect(serverStatus(failed("not_found", "/games not found"))).toBe("reachable");
    expect(serverStatus(failed("source_auth", "530"))).toBe("auth-failed");
    expect(serverStatus({ ...failed("source_host_key", "new"), hostKey: "SHA256:x" })).toBe("auth-failed");
  });
});

describe("a cloud drive", () => {
  it("shows its sign-in without being looked at", () => {
    const cloud = (signIn: "ok" | "none" | "again") => ({ cloud: { signIn, account: "" } });
    expect(shownStatus(cloud("ok"), undefined)).toBe("reachable");
    expect(shownStatus(cloud("ok"), "offline")).toBe("offline");
    expect(shownStatus(cloud("again"), "reachable")).toBe("signed-out");
    expect(shownStatus(cloud("none"), undefined)).toBe("signed-out");
    expect(shownStatus({}, undefined)).toBeUndefined();
    expect(serverStatus(failed("cloud_signed_out", "over"))).toBe("signed-out");
    expect(serverStatus(failed("cloud_unreachable", "Can't reach OneDrive"))).toBe("offline");
    expect(serverStatus(failed("cloud_rate_limited", "later"))).toBe("reachable");
  });

  it("needs the parts of its key, and no address", () => {
    const form = (more: Partial<SourceForm>): SourceForm => ({ name: "Drive", protocol: "gdrive", host: "", ...more });
    const google: CloudService = { id: "gdrive", available: true, key: "id_and_secret", appFolder: false };
    expect(formReady(form({ user: "id" }), google, false)).toBe(false);
    expect(formReady(form({ user: "id" }), google, true)).toBe(true);
    expect(formReady(form({ user: "id", clientSecret: "s" }), google, false)).toBe(true);
    const baidu: CloudService = { ...google, id: "baidu", appFolder: true };
    expect(formReady(form({ protocol: "baidu", user: "id", clientSecret: "s" }), baidu, false)).toBe(false);
    expect(formReady(form({ protocol: "baidu", user: "id", clientSecret: "s", share: "My app" }), baidu, false)).toBe(true);
    const onedrive: CloudService = { ...google, id: "onedrive", key: "id" };
    expect(formReady(form({ protocol: "onedrive", user: "id" }), onedrive, false)).toBe(true);
    // A server still needs its address.
    expect(formReady(form({ protocol: "ftp" }), undefined, false)).toBe(false);
  });
});
