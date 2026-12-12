import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installWindowStub } from "../test-utils/storage";
import { forgetAccountId, keepAccountId, keptUsersGone } from "./accountIdMemory";

beforeEach(() => installWindowStub());
afterEach(() => vi.unstubAllGlobals());

describe("users this app set an account ID for", () => {
  it("are called gone only when the PS4's list no longer has them", () => {
    keepAccountId("192.168.1.50", 0x10000001, "1122334455667788", "Sam");
    keepAccountId("192.168.1.50", 0x10000002, "8877665544332211", "Alex");
    keepAccountId("192.168.1.51", 0x10000003, "0102030405060708", "Kim");
    // An empty or unread list says nothing.
    expect(keptUsersGone("192.168.1.50", [])).toEqual([]);
    expect(keptUsersGone("192.168.1.50", [0x10000001, 0x10000002])).toEqual([]);
    const gone = keptUsersGone("192.168.1.50", [0x10000001]);
    expect(gone).toEqual([{ uid: 0x10000002, id: "8877665544332211", name: "Alex" }]);
    // Read: no longer said.
    forgetAccountId("192.168.1.50", 0x10000002);
    expect(keptUsersGone("192.168.1.50", [0x10000001])).toEqual([]);
  });
});
