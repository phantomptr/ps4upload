import { describe, expect, it } from "vitest";
import README from "../../../README.md?raw";
import { CRYPTO } from "./support";

// The README's Support table is the source the owner checks; the app must show the same addresses.

describe("support addresses", () => {
  it("match the README's crypto table exactly", () => {
    const rows = [...README.matchAll(/^\| (BTC|ETH|SOL|XRP) \| ([^|]+) \| `([^`]+)`/gm)].map((m) => ({
      coin: m[1],
      network: m[2].trim(),
      address: m[3],
    }));
    expect(rows).toEqual(CRYPTO.map(({ coin, network, address }) => ({ coin, network, address })));
  });
});
