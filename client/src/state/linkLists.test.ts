import { beforeEach, describe, expect, it, vi } from "vitest";

const cancel = vi.fn(async (_id: string) => undefined);
vi.mock("../api/archiveLinks", async (real) => ({
  ...(await real<typeof import("../api/archiveLinks")>()),
  cancelLinkList: (id: string) => cancel(id),
  getLinkLists: async () => [],
}));

import { parseLinkList } from "../api/archiveLinks";
import { loadEntries } from "../lib/activity";
import { stopActivity, useActivity } from "./activity";
import { listsOf, noteLinkLists } from "./linkLists";

const list = (state: string, more: object = {}) =>
  parseLinkList({
    id: "l1",
    console: "192.0.2.10",
    state,
    active: state === "running",
    links: [
      { name: "a.part1.rar", status: "done", written: 9, total: 9 },
      { name: "a.part2.rar", status: "running", written: 2, total: 8 },
    ],
    ...more,
  });
const entries = () => useActivity.getState().entries;

describe("a list of links among the running jobs", () => {
  beforeEach(() => {
    useActivity.setState({ entries: [], stoppable: {} });
    cancel.mockClear();
  });

  it("is one entry with the file it is at, and Stop stops the list", () => {
    noteLinkLists([list("running")]);
    noteLinkLists([list("running", { links: [{ name: "b.zip", status: "running", written: 4, total: 8 }] })]);
    expect(entries()).toHaveLength(1);
    expect(entries()[0]).toMatchObject({ kind: "link_list", label: "b.zip", bytes: 4, totalBytes: 8, outcome: "running" });
    stopActivity(entries()[0].id);
    expect(cancel).toHaveBeenCalledWith("l1");
    // Asked for again after a reload, not remembered as running.
    expect(loadEntries(JSON.stringify(entries()), Date.now())).toEqual([]);
  });

  it("ends as the list did, and is gone while it waits for its PS4", () => {
    for (const [state, outcome, errorKey] of [
      ["done", "done", undefined],
      ["failed", "failed", undefined],
      ["cancelled", "stopped", undefined],
      ["needs_password", "failed", "err_archive_password_required"],
    ] as const) {
      useActivity.setState({ entries: [], stoppable: {} });
      noteLinkLists([list("running")]);
      noteLinkLists([list(state)]);
      expect(entries()).toHaveLength(1);
      expect(entries()[0].outcome).toBe(outcome);
      expect(entries()[0].errorKey).toBe(errorKey);
    }
    useActivity.setState({ entries: [], stoppable: {} });
    noteLinkLists([list("running")]);
    noteLinkLists([list("waiting_console")]);
    expect(entries()).toEqual([]);
  });

  it("belongs to its own PS4", () => {
    expect(listsOf([list("done")], "192.0.2.10:9130")).toHaveLength(1);
    expect(listsOf([list("done")], "192.0.2.11")).toEqual([]);
  });
});
