import { describe, expect, it } from "vitest";
import en from "../i18n/locales/en";
import { FAQ_ENTRIES, faqAnswerKey, faqBlocks, faqQuestionKey, searchFaq } from "./faq";

describe("faq", () => {
  it("has a question and an answer in en.ts for every entry, and no stray ones", () => {
    const ids = new Set(FAQ_ENTRIES.map((e) => e.id));
    expect(ids.size).toBe(FAQ_ENTRIES.length);
    for (const e of FAQ_ENTRIES) {
      expect(en[faqQuestionKey(e.id)], e.id).toBeTruthy();
      expect(en[faqAnswerKey(e.id)], e.id).toBeTruthy();
    }
    const inEn = Object.keys(en)
      .filter((k) => /^faq_.+_[qa]$/.test(k))
      .map((k) => k.slice(4, -2));
    expect([...new Set(inEn)].sort()).toEqual([...ids].sort());
  });

  it("walks someone new from the network to save backups, by the app's own labels", () => {
    const names = en as Record<string, string>;
    for (const key of ["nav_connection", "add_console", "find_consoles", "send_helper", "helper_running", "nav_install", "nav_saves", "auto_backup_on"]) {
      expect(names[faqAnswerKey("connect")], key).toContain(names[key]);
    }
    expect(names[faqAnswerKey("connect")]).toContain("same router");
  });

  it("splits an answer into paragraphs and lists", () => {
    expect(faqBlocks("One.\nStill one.\n\n- a\n- b\nAfter.")).toEqual([
      { kind: "para", text: "One. Still one." },
      { kind: "list", items: ["a", "b"] },
      { kind: "para", text: "After." },
    ]);
    expect(faqBlocks("Intro:\n- x")).toEqual([
      { kind: "para", text: "Intro:" },
      { kind: "list", items: ["x"] },
    ]);
  });

  it("finds questions by every word", () => {
    const text = (k: string) => en[k] ?? k;
    expect(searchFaq(FAQ_ENTRIES, text, "").length).toBe(FAQ_ENTRIES.length);
    expect(searchFaq(FAQ_ENTRIES, text, "SmartScreen").map((e) => e.id)).toEqual(["windows"]);
    expect(searchFaq(FAQ_ENTRIES, text, "zzzz nothing")).toEqual([]);
  });
});
