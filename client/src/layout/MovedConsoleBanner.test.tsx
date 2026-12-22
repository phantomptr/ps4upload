import { isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import en from "../i18n/locales/en";
import { EngineError, type MoveLeft } from "../api/engine";
import { interpolate } from "../i18n";
import { consoleSettings, useConsoleSettingsStore } from "../state/consoleSettings";
import { MovedConsoleLeftView, retryLeft, useMovedStore } from "./MovedConsoleBanner";

const { moveConsole } = vi.hoisted(() => ({ moveConsole: vi.fn(async (): Promise<MoveLeft[]> => []) }));
vi.mock("../api/engine", async (original) => ({ ...(await original<typeof import("../api/engine")>()), moveConsole }));
vi.mock("../state/lang", async (original) => ({
  ...(await original<typeof import("../state/lang")>()),
  useTr: () => (key: string, vars?: Record<string, string | number>) => interpolate((en as Record<string, string>)[key], vars ?? {}),
}));

const A = "192.0.2.10";
const B = "192.0.2.11";
const LINKED: MoveLeft = { store: "mesh_drives", name: "Saves", why: "linked" };
const nothing = () => undefined;
const said = (stores: MoveLeft[], error?: string) =>
  renderToStaticMarkup(<MovedConsoleLeftView left={{ from: A, to: B, stores }} error={error} onRetry={nothing} onDismiss={nothing} />);

describe("what did not go along to a PS4's new address", () => {
  it("is named, and a linked drive has its own way to go on", () => {
    const both = said([{ store: "schedules", why: "exists" }, LINKED]);
    expect(both).toContain(`Not moved with it: ${en.schedules_title}.`);
    expect(both).toContain("press Unlink, press Retry here, then link them again");
  });

  it("says only what applies", () => {
    expect(said([LINKED])).not.toContain("Not moved with it");
    const unchecked = said([{ ...LINKED, why: "not_checked" }]);
    expect(unchecked).toContain("Mesh Drive (Saves)");
    expect(unchecked).not.toContain("press Unlink");
  });

  it("has a Retry button, and shows why it failed", () => {
    const onRetry = vi.fn();
    // The view as the banner's parts, to press the button without a browser.
    let action: ReactNode;
    const Look = () => {
      const view = MovedConsoleLeftView({ left: { from: A, to: B, stores: [LINKED] }, onRetry, onDismiss: nothing }) as ReactElement<{ action: ReactNode }>;
      action = view.props.action;
      return view;
    };
    expect(renderToStaticMarkup(<Look />)).toContain(en.retry);
    if (!isValidElement<{ onClick: () => void }>(action)) throw new Error("no button");
    action.props.onClick();
    expect(onRetry).toHaveBeenCalledTimes(1);
    expect(said([LINKED], "it broke")).toContain("it broke");
  });
});

describe("Retry", () => {
  beforeEach(() => {
    moveConsole.mockReset();
    useConsoleSettingsStore.setState({ byConsole: {} });
    useMovedStore.setState({ left: { from: A, to: B, stores: [LINKED] }, moving: false, error: null });
  });

  it("asks the engine for the same move, leaves the app's own settings alone, and ends the message", async () => {
    // Set for the PS4 at its new address since; the old address has some of another PS4 by now.
    useConsoleSettingsStore.getState().set(B, { autoBringUp: true });
    useConsoleSettingsStore.getState().set(A, { autoBringUp: false, reconnect: true });
    moveConsole.mockResolvedValueOnce([]);
    await retryLeft();
    expect(moveConsole).toHaveBeenCalledWith(A, B, expect.anything());
    expect([consoleSettings(B).autoBringUp, consoleSettings(B).reconnect, consoleSettings(A).reconnect]).toEqual([true, false, true]);
    expect(useMovedStore.getState()).toMatchObject({ left: null, moving: false, error: null });
  });

  it("keeps what still stays, and what it was after a failure", async () => {
    const other: MoveLeft = { store: "schedules", why: "exists" };
    moveConsole.mockResolvedValueOnce([other]);
    await retryLeft();
    expect(useMovedStore.getState().left).toEqual({ from: A, to: B, stores: [other] });
    const busy = new EngineError("http", "a save backup is running", 409, "busy");
    moveConsole.mockRejectedValueOnce(busy);
    await retryLeft();
    expect(useMovedStore.getState()).toMatchObject({ left: { stores: [other] }, moving: false, error: busy });
  });
});
