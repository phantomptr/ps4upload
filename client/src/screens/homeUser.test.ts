import { describe, expect, it } from "vitest";
import { greetingPart, pickGreetedName, userInitials } from "./homeUser";

describe("Home's greeting", () => {
  it("names the user at the PS4, else the first one with a name", () => {
    const users = [
      { slot: 1, name: " " },
      { slot: 2, name: "Robin" },
      { slot: 3, name: "Sam" },
    ];
    expect(pickGreetedName(users, 3)).toBe("Sam");
    expect(pickGreetedName(users, 0)).toBe("Robin");
    // The one at the PS4 has no name: nobody, not someone else.
    expect(pickGreetedName(users, 1)).toBeNull();
    expect(pickGreetedName([], 0)).toBeNull();
  });

  it("initials and the hour", () => {
    expect(userInitials("Jane Doe")).toBe("JD");
    expect(userInitials("phantom_ptr")).toBe("PP");
    expect(userInitials("robin")).toBe("R");
    expect([4, 5, 11, 12, 17, 18].map(greetingPart)).toEqual(["evening", "morning", "morning", "afternoon", "afternoon", "evening"]);
  });
});
