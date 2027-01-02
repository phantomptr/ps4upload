import { afterEach, describe, expect, it, vi } from "vitest";

import { EngineError } from "../api/engine";
import { transfersOutcome } from "../lib/activity";
import { ensureLocale } from "../i18n";
import de from "../i18n/locales/de";
import { errorWords } from "./activity";
import { useLangStore } from "./lang";

// The history kept the engine's English ("another job runs"), in every language.
describe("an error in the history", () => {
  const before = useLangStore.getState().lang;
  afterEach(() => {
    useLangStore.setState({ lang: before });
    vi.unstubAllGlobals();
  });

  it("is in the app's language, with the engine's words as details", async () => {
    await ensureLocale("de");
    useLangStore.setState({ lang: "de" });
    const said = errorWords(new EngineError("http", "another job runs", 409, "busy"));
    expect(said.split("\n")[0]).toBe(de.err_busy);
    expect(said).toContain("another job runs");
  });

  it("keeps an error nobody knows as it is", () => {
    expect(errorWords(new Error("odd"))).toBe("odd");
  });

  it("an upload's reason comes with its text", () => {
    const t = { id: "a", state: "failed", bytesDone: 0, bytesTotal: 9, error: "needs 5 GB", reason: "no_room" };
    expect(transfersOutcome(["a"], [t] as never)).toMatchObject({ outcome: "failed", error: "needs 5 GB", reason: "no_room" });
  });
});
