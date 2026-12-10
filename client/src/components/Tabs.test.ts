import { expect, it } from "vitest";
import { readingKey } from "./Tabs";

it("Left and Right follow the way the page is read", () => {
  expect(readingKey("ArrowLeft", true)).toBe("ArrowRight");
  expect(readingKey("ArrowRight", true)).toBe("ArrowLeft");
  expect(readingKey("ArrowLeft", false)).toBe("ArrowLeft");
  expect(readingKey("Home", true)).toBe("Home");
});
