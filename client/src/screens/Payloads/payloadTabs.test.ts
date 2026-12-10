import { describe, expect, it } from "vitest";
import { defaultPayloadTab, PAYLOAD_TABS, resolvePayloadTab } from "./payloadTabs";

describe("payload tabs", () => {
  it("are the library, the PS4 and sending a file", () => {
    expect(PAYLOAD_TABS).toEqual(["catalog", "ps4", "send"]);
    expect(defaultPayloadTab(true)).toBe("ps4");
    expect(defaultPayloadTab(false)).toBe("catalog");
  });

  it("open by their address, with the default for none or an unknown one", () => {
    expect(resolvePayloadTab("send", null, "catalog")).toEqual({ tab: "send", open: null });
    expect(resolvePayloadTab("ps4", "processes", "catalog")).toEqual({ tab: "ps4", open: "processes" });
    expect(resolvePayloadTab(null, null, "ps4").tab).toBe("ps4");
    expect(resolvePayloadTab("toString", null, "catalog").tab).toBe("catalog");
  });

  it("an earlier version's address opens the part that replaced it", () => {
    expect(resolvePayloadTab("library", null, "ps4")).toEqual({ tab: "catalog", open: null });
    expect(resolvePayloadTab("sources", null, "ps4")).toEqual({ tab: "catalog", open: "sources" });
    expect(resolvePayloadTab("running", null, "catalog")).toEqual({ tab: "ps4", open: "processes" });
  });
});
