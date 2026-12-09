/**
 * The FAQ screen's questions: the same as the repo's FAQ.md, kept as translated strings
 * (`faq_<id>_q`, `faq_<id>_a`) so every language reads them. An answer is plain text: paragraphs
 * split by a blank line, lines that start with "- " are a list.
 */

export interface FaqEntry {
  id: string;
  /** A command shown under the answer, as it is (never translated). */
  code?: string;
}

export const FAQ_ENTRIES: FaqEntry[] = [
  { id: "what" },
  { id: "need" },
  { id: "download" },
  { id: "connect" },
  { id: "pairing" },
  { id: "install" },
  { id: "install_errors" },
  { id: "payloads" },
  { id: "remote_play" },
  { id: "signin" },
  { id: "updates" },
  { id: "launch" },
  { id: "logs" },
  { id: "mac", code: "xattr -dr com.apple.quarantine /Applications/PS4Upload.app" },
  { id: "windows" },
  { id: "linux" },
  { id: "ps5" },
];

export const faqQuestionKey = (id: string) => `faq_${id}_q`;
export const faqAnswerKey = (id: string) => `faq_${id}_a`;

export type FaqBlock = { kind: "para"; text: string } | { kind: "list"; items: string[] };

/** An answer's paragraphs and lists. */
export function faqBlocks(answer: string): FaqBlock[] {
  const blocks: FaqBlock[] = [];
  for (const chunk of answer.replace(/\r\n/g, "\n").split(/\n\s*\n/)) {
    let para: string[] = [];
    let items: string[] = [];
    const endPara = () => {
      if (para.length) blocks.push({ kind: "para", text: para.join(" ") });
      para = [];
    };
    const endList = () => {
      if (items.length) blocks.push({ kind: "list", items });
      items = [];
    };
    for (const raw of chunk.split("\n")) {
      const line = raw.trim();
      if (!line) continue;
      if (line.startsWith("- ")) {
        endPara();
        items.push(line.slice(2).trim());
      } else {
        endList();
        para.push(line);
      }
    }
    endPara();
    endList();
  }
  return blocks;
}

/** The entries whose question or answer has every word of `query` (any case). */
export function searchFaq(
  entries: FaqEntry[],
  text: (key: string) => string,
  query: string,
): FaqEntry[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return entries;
  return entries.filter((e) => {
    const hay = `${text(faqQuestionKey(e.id))}\n${text(faqAnswerKey(e.id))}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}
