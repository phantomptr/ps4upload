import { describe, expect, it } from "vitest";
import { serverStatus } from "./Sources";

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
