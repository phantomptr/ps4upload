import { beforeEach, describe, expect, it } from "vitest";
import { recallRoute, rememberRoute } from "../lib/consoleRoutes";
import { hostIdOf } from "../lib/movedConsole";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { installStorage } from "../test-utils/storage";
import { consoleSettings, useConsoleSettingsStore } from "./consoleSettings";
import { useConsolesStore } from "./consoles";
import { useDiscoverStore } from "./discover";
import { changeSetupAddress, setUpPs4, useFirstRunSetup } from "./firstRunSetup";
import { forgetConsole } from "./forgetConsole";

const A = "192.0.2.10";
const B = "192.0.2.11";

beforeEach(() => {
  installStorage();
  useConsolesStore.setState({ consoles: [], selected: null });
  usePayloadsStore.setState({ ports: {}, helperPorts: {} });
  useConsoleSettingsStore.setState({ byConsole: {} });
  useDiscoverStore.setState({ found: null });
  useFirstRunSetup.setState({ addr: null, expectHelper: false, added: false, draft: null });
});

describe("a PS4 added and taken off again", () => {
  it("is known by its ID from the last look as soon as it is added", () => {
    useDiscoverStore.setState({ found: [{ addr: A, hostId: "AA" }, { addr: B, hostId: "BB" }] });
    useConsolesStore.getState().add(A);
    expect(hostIdOf(A)).toBe("AA");
    expect(hostIdOf(B)).toBeUndefined();
  });

  it("starts with the defaults when it is added again; the others keep theirs", () => {
    for (const a of [A, B]) {
      useConsolesStore.getState().add(a);
      usePayloadsStore.getState().setPort(a, 9090);
      usePayloadsStore.getState().setHelperPort(a, 9100);
      useConsoleSettingsStore.getState().set(a, { autoBringUp: true });
      rememberRoute(a, "/files");
    }
    forgetConsole(A);
    useConsolesStore.getState().add(A);
    expect(usePayloadsStore.getState().portFor(A)).toBe(ELF_LOADER_PORT);
    expect(usePayloadsStore.getState().helperPortFor(A)).toBe(ELF_LOADER_PORT);
    expect(consoleSettings(A).autoBringUp).toBe(false);
    expect(recallRoute(A)).toBeNull();
    expect(usePayloadsStore.getState().portFor(B)).toBe(9090);
    expect(consoleSettings(B).autoBringUp).toBe(true);
    expect(recallRoute(B)).toBe("/files");
  });
});

describe("the setup steps' Change address", () => {
  it("takes off the PS4 they added, and keeps what was typed", () => {
    setUpPs4(A, "Den");
    changeSetupAddress();
    expect(useConsolesStore.getState().consoles).toEqual([]);
    expect(useFirstRunSetup.getState()).toMatchObject({ addr: null, draft: { addr: A, name: "Den" } });
  });
  it("leaves one that was on the list before", () => {
    useConsolesStore.getState().add(A, "Den");
    setUpPs4(A);
    changeSetupAddress();
    expect(useConsolesStore.getState().consoles).toEqual([{ addr: A, name: "Den" }]);
  });
});
