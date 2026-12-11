import { describe, expect, it } from "vitest";

import type { SavedConsole } from "../state/consoles";
import { Clock, merge, type LwwMap } from "./meshCrdt";
import { adoptBaseline, consoleKey, consolesFrom, localView, plan, settingKey, stampLocal } from "./meshShare";

const PIN = "nav.pinned";

/** A device: its PS4s, its settings, its copy of the map and its clock. */
function device(name: string, consoles: SavedConsole[], settings: Record<string, string> = {}) {
  let wall = 1_000;
  const clock = new Clock(name, undefined, () => wall);
  const store = new Map(Object.entries(settings));
  let list = consoles;
  const view = () => localView(list, (k) => store.get(k) ?? null);
  // The app takes its baseline when sharing starts.
  let m: LwwMap = stampLocal({}, view(), clock, true);
  return {
    get list() {
      return list;
    },
    store,
    tick(ms = 1000) {
      wall += ms;
    },
    edit(f: (l: SavedConsole[]) => SavedConsole[]) {
      list = f(list);
      m = stampLocal(m, view(), clock);
    },
    set(k: string, v: string) {
      store.set(k, v);
      m = stampLocal(m, view(), clock);
    },
    /** Syncs with a PS4's copy and returns the PS4's new copy. */
    sync(ps4: LwwMap): LwwMap {
      m = stampLocal(m, view(), clock);
      const merged = merge(adoptBaseline(m, ps4), ps4);
      const todo = plan(merged, view(), list);
      for (const [s, v] of todo.settings) {
        if (v === null) store.delete(s.id);
        else store.set(s.id, v);
      }
      if (todo.consoles) list = todo.consoles;
      m = merged;
      return merged;
    },
  };
}

const slim = (name = "Slim"): SavedConsole => ({ addr: "192.0.2.99", name });
const pro = (name = "Pro"): SavedConsole => ({ addr: "192.0.2.100", name });

describe("the list of PS4s through the PS4s", () => {
  it("the same PS4 on two devices stays one entry", () => {
    const mac = device("mac", [slim()]);
    const phone = device("phone", [slim(), pro()]);
    const x = phone.sync(mac.sync({}));
    const again = mac.sync(x);
    expect(mac.list).toEqual([slim(), pro()]);
    expect(phone.sync(again)).toEqual(x);
  });

  it("one removed on one device stays removed through another PS4's stale copy", () => {
    const mac = device("mac", [slim(), pro()]);
    const phone = device("phone", [slim(), pro()]);
    let x = mac.sync({});
    let y = phone.sync(mac.sync({}));
    mac.tick();
    mac.edit((l) => l.filter((c) => c.name !== "Pro"));
    x = mac.sync(x);
    y = phone.sync(y);
    expect(phone.list).toHaveLength(2);
    phone.sync(x);
    expect(phone.list).toEqual([slim()]);
    // And it carries the removal to the stale PS4; the Mac never sees it again.
    y = phone.sync(y);
    mac.sync(y);
    expect(mac.list).toEqual([slim()]);
    expect(y[consoleKey("192.0.2.100")].v).toBeNull();
  });

  it("one removed elsewhere and added again comes back, and a rename reaches everyone", () => {
    const mac = device("mac", [slim(), pro()]);
    let x = mac.sync({});
    mac.tick();
    mac.edit((l) => l.filter((c) => c.name !== "Pro"));
    x = mac.sync(x);
    const phone = device("phone", []);
    phone.tick(5000);
    phone.edit(() => [pro("Pro again")]);
    x = mac.sync(phone.sync(x));
    expect(mac.list.map((c) => c.addr)).toContain("192.0.2.100");
    mac.tick(9000);
    mac.edit((l) => l.map((c) => (c.addr === "192.0.2.99" ? slim("Living room") : c)));
    phone.sync(mac.sync(x));
    expect(phone.list.find((c) => c.addr === "192.0.2.99")?.name).toBe("Living room");
  });

  it("a second device takes the first one's name, whatever their ids", () => {
    for (const [first, second] of [
      ["aaa", "zzz"],
      ["zzz", "aaa"],
    ]) {
      const mac = device(first, [slim("Living room")]);
      const phone = device(second, [slim("PS4")]);
      mac.sync(phone.sync(mac.sync({})));
      for (const d of [mac, phone]) expect(d.list[0].name).toBe("Living room");
    }
  });

  it("never lists one address twice", () => {
    expect(consolesFrom({}, [slim("a"), slim("b"), pro()]).map((c) => c.name)).toEqual(["a", "Pro"]);
  });
});

describe("settings through the PS4s", () => {
  it("a new device takes what others changed; its untouched set-up does not win", () => {
    const mac = device("mac", [], { [PIN]: '["/files"]' });
    mac.tick();
    mac.set(PIN, '["/files","/games"]');
    const phone = device("phone", [], { [PIN]: '["/install"]' });
    const x = mac.sync({});
    phone.sync(x);
    expect(phone.store.get(PIN)).toBe('["/files","/games"]');
    expect(x[settingKey(PIN)].v).toBe('["/files","/games"]');
  });

  it("the later of two changes wins on every device, whichever syncs first", () => {
    const a = device("a", []);
    const b = device("b", []);
    a.tick(10);
    a.set(PIN, "A");
    b.tick(20);
    b.set(PIN, "B");
    a.sync(b.sync(a.sync({})));
    expect([a.store.get(PIN), b.store.get(PIN)]).toEqual(["B", "B"]);
  });
});
