import { describe, expect, it } from "vitest";
import { parseTitle, type CollectionTitle } from "../api/collection";
import type { InstallItem } from "./install";
import { sendPlan } from "./sendGames";

const t = (id: string, over: Record<string, unknown>): CollectionTitle => parseTitle({ title_id: id, name: id || "odd", state: "unknown", ...over })!;

describe("sending several games to a PS4", () => {
  const lib = {
    titles: [
      t("CUSA00001", { install_next: ["/g.pkg", "/u.pkg"] }),
      t("CUSA00002", { installed: { version: "01.00" }, install_next: [] }),
      t("CUSA00003", { install_next: [] }),
    ],
  };
  const pick = (...ids: string[]) => ids.map((titleId) => ({ titleId, copies: [] }));
  it("lists what it lacks, and counts the rest", () => {
    expect(sendPlan(lib, pick("CUSA00001", "CUSA00002", "CUSA00003", "CUSA00009"), [], "a")).toEqual({
      paths: ["/g.pkg", "/u.pkg"],
      upToDate: 1,
      nothing: 2,
    });
  });
  it("leaves out what is on that PS4's list already", () => {
    const items = [{ addr: "a", path: "/g.pkg", state: "waiting" }, { addr: "b", path: "/u.pkg", state: "waiting" }] as InstallItem[];
    expect(sendPlan(lib, pick("CUSA00001"), items, "a").paths).toEqual(["/u.pkg"]);
  });
  it("sends a package without a title ID as it is", () => {
    const odd = t("", { copies: [{ path: "/odd.pkg", file: "odd.pkg", kind: "other" }] });
    expect(sendPlan(lib, [odd], [], "a").paths).toEqual(["/odd.pkg"]);
  });
});
