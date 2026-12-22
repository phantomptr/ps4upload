/**
 * The FAQ screen's questions: the same as the repo's FAQ.md, kept as translated strings
 * (`faq_<id>_q`, `faq_<id>_a`) so every language reads them. An answer is plain text: paragraphs
 * split by a blank line, lines that start with "- " are a list.
 */

/** The FAQ's tabs, in order (`faq_topic_<id>` names each). */
export const FAQ_TOPICS = ["start", "games", "console", "app"] as const;
export type FaqTopic = (typeof FAQ_TOPICS)[number];

export interface FaqEntry {
  id: string;
  topic: FaqTopic;
  /** A command shown under the answer, as it is (never translated). */
  code?: string;
}

export const FAQ_ENTRIES: FaqEntry[] = [
  { id: "what", topic: "start" },
  { id: "need", topic: "start" },
  { id: "download", topic: "start" },
  { id: "connect", topic: "start" },
  { id: "goldhen", topic: "start" },
  { id: "loader", topic: "start" },
  { id: "pairing", topic: "start" },
  { id: "ps5", topic: "start" },
  { id: "install", topic: "games" },
  { id: "install_errors", topic: "games" },
  { id: "launch", topic: "games" },
  { id: "saves", topic: "games" },
  { id: "cheats", topic: "games" },
  { id: "share", topic: "games" },
  { id: "mesh_drive", topic: "console" },
  { id: "payloads", topic: "console" },
  { id: "users", topic: "console" },
  { id: "signin", topic: "console" },
  { id: "remote_play", topic: "console" },
  { id: "tailscale", topic: "console" },
  { id: "fan", topic: "console" },
  { id: "updates", topic: "app" },
  { id: "logs", topic: "app" },
  { id: "minion", topic: "app" },
  { id: "docker", topic: "app" },
  { id: "allow_host", topic: "app", code: "PS4UPLOAD_ALLOW_HOST=ps4.example.com" },
  { id: "mac", topic: "app", code: "xattr -dr com.apple.quarantine /Applications/PS4Upload.app" },
  { id: "windows", topic: "app" },
  { id: "linux", topic: "app" },
  { id: "linux_video", topic: "app" },
];

/** The address of one answer, opened (a Help link, a copied link). */
export function faqLink(id: string): string {
  return `/faq?item=${encodeURIComponent(id)}`;
}

/** The topic an address opens: the one of `?item=` when it names a question, else `?topic=`,
 *  else the first. */
export function faqTopicFor(item: string | null, topic: string | null): FaqTopic {
  const e = FAQ_ENTRIES.find((x) => x.id === item);
  if (e) return e.topic;
  return (FAQ_TOPICS as readonly string[]).includes(topic ?? "") ? (topic as FaqTopic) : FAQ_TOPICS[0];
}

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
