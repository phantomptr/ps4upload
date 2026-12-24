import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ConsoleNameEditor } from "../components/ConsoleNameEditor";
import type { ActivityEntry } from "../lib/activity";
import { CONSOLE_NAME_MAX } from "../state/consoles";
import { tr } from "../state/lang";
import { consoleInitials, listedName, workOn } from "./ConsoleAvatar";
import { consoleMenuItems, consoleShortcut } from "./ConsoleSwitcher";

function menu(index: number, count: number) {
  const calls: string[] = [];
  const items = consoleMenuItems({
    tr,
    index,
    count,
    onRename: () => calls.push("rename"),
    onMove: (to) => calls.push(`move:${to}`),
    onAdd: () => calls.push("add"),
    onManage: () => calls.push("manage"),
    onRemove: () => calls.push("remove"),
  });
  return { items, calls };
}

describe("a PS4's menu", () => {
  it("offers Rename first and Remove last", () => {
    const { items } = menu(1, 3);
    expect(items.map((i) => i.label)).toEqual(["Rename", "Move up", "Move down", "Add a PS4", "Manage PS4s", "Remove"]);
    expect(items[5].destructive).toBe(true);
  });
  it("each item does its own thing, and the moves keep their edges", () => {
    const { items, calls } = menu(0, 3);
    items.forEach((i) => {
      if (!i.disabled) i.onSelect();
    });
    expect(items[1].disabled).toBe(true); // nothing above the first
    expect(calls).toEqual(["rename", "move:1", "add", "manage", "remove"]);
    expect(menu(2, 3).items[2].disabled).toBe(true);
  });
  it("with one PS4 there is nothing to move", () => {
    expect(menu(0, 1).items.map((i) => i.label)).toEqual(["Rename", "Add a PS4", "Manage PS4s", "Remove"]);
  });
});

describe("a PS4's name and letters", () => {
  it.each([
    ["Living Room PS4", "LR"],
    ["PS4Pro", "Pr"],
    ["PS4 Slim", "Sl"],
    ["PlayStation 4", "4"],
    ["PS4", "PS"],
    ["PS4 (192.168.0.23)", "23"],
    ["リビング", "リビ"],
    ["", "PS"],
  ])("%s -> %s", (name, letters) => expect(consoleInitials(name)).toBe(letters));

  it("one without a name of its own says its address, so two of them differ", () => {
    expect(listedName({ addr: "192.168.0.23" }, tr)).toBe("PS4 (192.168.0.23)");
    expect(listedName({ addr: "192.168.0.23", name: "Attic" }, tr)).toBe("Attic");
  });
});

describe("what runs on a PS4", () => {
  const entry = (e: Partial<ActivityEntry>): ActivityEntry => ({
    id: "1",
    kind: "upload",
    label: "x",
    addr: "10.0.0.5",
    startedAt: 0,
    endedAt: null,
    outcome: "running",
    ...e,
  });
  it("an upload says how far it is, before anything else that runs", () => {
    const list = [entry({ kind: "save_backup" }), entry({ kind: "install" }), entry({ kind: "extract", bytes: 37.9, totalBytes: 100 })];
    expect(workOn(list, "10.0.0.5")).toBe("upload:37");
    expect(workOn(list.slice(0, 2), "10.0.0.5")).toBe("install:");
    expect(workOn(list.slice(0, 1), "10.0.0.5")).toBe("save_backup:");
  });
  it("only its own, and only what still runs", () => {
    expect(workOn([entry({ addr: "10.0.0.6" }), entry({ outcome: "done", endedAt: 1 })], "10.0.0.5")).toBe("");
    expect(workOn([entry({ addr: undefined })], "10.0.0.5")).toBe("");
  });
  it("a copy to another PS4 shows on both", () => {
    const list = [entry({ kind: "copy_to_ps4", addr: "10.0.0.6", fromAddr: "10.0.0.5" })];
    expect(workOn(list, "10.0.0.5")).toBe("copy_to_ps4:");
    expect(workOn(list, "10.0.0.6")).toBe("copy_to_ps4:");
  });
});

describe("Alt and a number", () => {
  const key = (code: string, more = {}) => consoleShortcut({ code, altKey: true, ctrlKey: false, metaKey: false, shiftKey: false, ...more });
  it("counts from one, whatever character the layout makes of it", () => {
    expect(key("Digit1")).toBe(0);
    expect(key("Digit9")).toBe(8);
    expect(key("Digit0")).toBeNull();
    expect(key("KeyA")).toBeNull();
  });
  it("leaves other combinations alone", () => {
    expect(key("Digit1", { altKey: false })).toBeNull();
    expect(key("Digit1", { ctrlKey: true })).toBeNull();
    expect(key("Digit1", { metaKey: true })).toBeNull();
  });
});

describe("the name field", () => {
  const html = renderToStaticMarkup(
    <ConsoleNameEditor name="" fallback="PS4 (192.168.0.5)" onSave={() => {}} onCancel={() => {}} testId="t" />,
  );
  it("says what an empty name becomes in the list", () => {
    expect(html).toContain('placeholder="PS4 (192.168.0.5)"');
    expect(html).toContain("Leave it empty to use PS4 (192.168.0.5)");
    expect(html).toContain(`maxLength="${CONSOLE_NAME_MAX}"`);
  });
});
