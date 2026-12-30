import { beforeEach, expect, it, vi } from "vitest";
import { useConsolesStore } from "./consoles";
import { arrived, destinationOf, selectAndGo } from "./selectAndGo";

const A = "192.0.2.10";
const B = "192.0.2.20";

beforeEach(() => {
  arrived();
  useConsolesStore.setState({ consoles: [{ addr: A, name: "a" }, { addr: B, name: "b" }], selected: A });
});

it("a switch made for a page says which, until it has landed", () => {
  const navigate = vi.fn();
  selectAndGo(B, "/games/CUSA00001", navigate);
  expect(useConsolesStore.getState().selected).toBe(B);
  expect(navigate).toHaveBeenCalledWith("/games/CUSA00001");
  expect(destinationOf(B)).toBe("/games/CUSA00001");
  expect(destinationOf(A)).toBeNull();
  arrived();
  expect(destinationOf(B)).toBeNull();
});

it("the PS4 on show already: only the page opens", () => {
  const navigate = vi.fn();
  selectAndGo(A, "/play", navigate);
  expect(navigate).toHaveBeenCalledTimes(1);
  expect(destinationOf(A)).toBeNull();
});
