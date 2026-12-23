import { afterEach, describe, expect, it, vi } from "vitest";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { startAndroidWidget, widgetConfig } from "./androidWidget";

const saved = (addr: string, name?: string): SavedConsole => ({ addr, name });

afterEach(() => {
  vi.unstubAllGlobals();
  useConsolesStore.setState({ consoles: [] });
});

describe("the Android home screen widget", () => {
  it("gets the first three PS4s by name and address, and nothing else about them", () => {
    const secret = { ...saved("192.168.1.10:9130", " Living room "), credential: "secret-key" };
    const json = widgetConfig([
      secret,
      saved("192.168.1.10", "The same one"),
      saved("192.168.1.11"),
      saved(" ", "No address"),
      saved("192.168.1.12", "Three"),
      saved("192.168.1.13", "Four"),
    ]);
    expect(JSON.parse(json).consoles).toEqual([
      { name: "Living room", host: "192.168.1.10" },
      { name: "192.168.1.11", host: "192.168.1.11" },
      { name: "Three", host: "192.168.1.12" },
    ]);
    expect(json).not.toContain("secret");
    const { words } = JSON.parse(json);
    expect(words).toEqual({ on: "On", rest: "Rest mode", off: "Not answering", none: "Open PS4Upload to add your PS4" });
  });

  it("is told of a change once, and does nothing without the bridge", () => {
    vi.stubGlobal("window", {});
    startAndroidWidget()();
    const set = vi.fn();
    vi.stubGlobal("window", { PS4UploadWidget: { set } });
    const stop = startAndroidWidget();
    expect(set).toHaveBeenCalledTimes(1);
    useConsolesStore.setState({ consoles: [saved("192.168.1.10", "Den")] });
    useConsolesStore.setState({ consoles: [saved("192.168.1.10", "Den")] });
    expect(set).toHaveBeenCalledTimes(2);
    stop();
    useConsolesStore.setState({ consoles: [] });
    expect(set).toHaveBeenCalledTimes(2);
  });
});
