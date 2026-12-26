import { describe, expect, it } from "vitest";
import { lookResult, whyNotFound } from "./lookForConsole";

const A = "192.0.2.10";
const B = "192.0.2.20";

describe("looking for a PS4 that does not answer", () => {
  it("is there after all", () => {
    expect(lookResult(A, "id1", [{ addr: A, hostId: "id1" }], [A])).toEqual({ kind: "there", resting: false });
    expect(lookResult(A, "id1", [{ addr: A, hostId: "id1", resting: true }], [A])).toEqual({ kind: "there", resting: true });
  });

  it("is the same one at a new address, by its ID", () => {
    expect(lookResult(A, "id1", [{ addr: B, hostId: "id1" }], [A])).toEqual({ kind: "moved", to: B });
  });

  it("another PS4's ID is never offered", () => {
    expect(lookResult(A, "id1", [{ addr: B, hostId: "id2" }], [A])).toEqual({ kind: "none" });
  });

  it("without a known ID, one unknown PS4 is asked about; one of two, or a saved one, is not", () => {
    expect(lookResult(A, undefined, [{ addr: B }], [A])).toEqual({ kind: "maybe", to: B });
    expect(lookResult(A, undefined, [{ addr: B }, { addr: "192.0.2.30" }], [A])).toEqual({ kind: "none" });
    expect(lookResult(A, undefined, [{ addr: B }], [A, B])).toEqual({ kind: "none" });
    expect(lookResult(A, undefined, [], [A])).toEqual({ kind: "none" });
  });
});

describe("whyNotFound", () => {
  const way = { vpn: null, sameNetwork: null, own: null };

  it("names a VPN before anything else", () => {
    expect(whyNotFound(A, { vpn: "wg0", sameNetwork: false, own: "10.0.0.2" })).toEqual({ key: "why_vpn", params: { name: "wg0" } });
  });

  it("names another network with both addresses", () => {
    expect(whyNotFound(A, { ...way, sameNetwork: false, own: "10.0.0.2" })).toEqual({ key: "why_other_network", params: { ps4: A, own: "10.0.0.2" } });
  });

  it("says nothing it doesn't know", () => {
    expect(whyNotFound(A, way)).toBeUndefined();
    expect(whyNotFound(A, { ...way, sameNetwork: true, own: "192.168.1.7" })).toBeUndefined();
    expect(whyNotFound(A, { ...way, sameNetwork: false })).toBeUndefined();
  });
});
