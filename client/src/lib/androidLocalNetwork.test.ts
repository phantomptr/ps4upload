import { describe, expect, it, vi } from "vitest";
import { localNetworkBlocked, requestLocalNetwork } from "./androidLocalNetwork";

const win = (net?: object) => ({ PS4UploadNet: net }) as unknown as Window;

describe("Android's local network permission", () => {
  it("blocks only when the Android app says so", () => {
    expect(localNetworkBlocked(undefined)).toBe(false);
    expect(localNetworkBlocked(win())).toBe(false);
    expect(localNetworkBlocked(win({ granted: () => true }))).toBe(false);
    expect(localNetworkBlocked(win({ granted: () => false }))).toBe(true);
    expect(localNetworkBlocked(win({ granted: () => { throw new Error("x"); } }))).toBe(false);
  });
  it("asks through the app", () => {
    const request = vi.fn();
    requestLocalNetwork(win({ granted: () => false, request }));
    expect(request).toHaveBeenCalledOnce();
    expect(() => requestLocalNetwork(win())).not.toThrow();
  });
});
