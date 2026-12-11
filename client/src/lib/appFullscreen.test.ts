import { beforeEach, describe, expect, it, vi } from "vitest";

const setFullscreen = vi.hoisted(() => vi.fn(async (_on: boolean) => undefined));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ setFullscreen }) }));
vi.mock("./tauriEnv", () => ({ isTauriEnv: () => true }));
vi.mock("./platform", () => ({
  isAndroid: () => false,
  isIOS: () => false,
  isMacOrLinuxDesktop: () => true,
  isMobile: () => false,
}));
import { appFullscreen } from "./appFullscreen";

describe("a joined game's full screen", () => {
  beforeEach(() => {
    setFullscreen.mockClear();
    vi.stubGlobal("document", { documentElement: { style: {} }, body: { style: {} } });
    vi.stubGlobal("screen", {});
  });

  it("is the window's in the desktop app", async () => {
    await appFullscreen(true);
    expect(setFullscreen).toHaveBeenLastCalledWith(true);
    await appFullscreen(false);
    expect(setFullscreen).toHaveBeenLastCalledWith(false);
  });
});
