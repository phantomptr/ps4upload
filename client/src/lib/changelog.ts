/**
 * CHANGELOG.md as simple blocks for the About screen: headings, bullet lists and paragraphs.
 * Only what the changelog uses; no general markdown. `**bold**` and `code` stay as inline marks.
 */

export type Inline = { text: string; bold?: boolean; code?: boolean };

export type Block =
  | { kind: "heading"; level: number; text: string }
  | { kind: "list"; items: Inline[][] }
  | { kind: "para"; text: Inline[] };

/** Splits `**bold**` and `` `code` `` out of a line; links keep their words only. */
export function parseInline(s: string): Inline[] {
  const plain = s.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1");
  const out: Inline[] = [];
  const re = /\*\*(.+?)\*\*|`([^`]+)`/g;
  let at = 0;
  for (let m = re.exec(plain); m; m = re.exec(plain)) {
    if (m.index > at) out.push({ text: plain.slice(at, m.index) });
    if (m[1] !== undefined) out.push({ text: m[1], bold: true });
    else out.push({ text: m[2], code: true });
    at = m.index + m[0].length;
  }
  if (at < plain.length) out.push({ text: plain.slice(at) });
  return out;
}

/** The changelog's blocks. Its title and the line under it (before the first `---`) are left
 *  out: the screen has its own heading. A bullet's indented lines continue the bullet. */
export function parseChangelog(md: string): Block[] {
  const lines = md.replace(/\r\n/g, "\n").split("\n");
  const rule = lines.findIndex((l) => l.trim() === "---");
  const body = rule >= 0 ? lines.slice(rule + 1) : lines;
  const blocks: Block[] = [];
  let item: string | null = null;
  let items: string[] = [];
  let para: string[] = [];

  const endItem = () => {
    if (item !== null) items.push(item);
    item = null;
  };
  const endList = () => {
    endItem();
    if (items.length) blocks.push({ kind: "list", items: items.map(parseInline) });
    items = [];
  };
  const endPara = () => {
    if (para.length) blocks.push({ kind: "para", text: parseInline(para.join(" ")) });
    para = [];
  };

  for (const raw of body) {
    const line = raw.trimEnd();
    const heading = /^(#{1,6})\s+(.*)$/.exec(line);
    const bullet = /^[-*]\s+(.*)$/.exec(line);
    if (heading) {
      endList();
      endPara();
      blocks.push({ kind: "heading", level: heading[1].length, text: heading[2].trim() });
    } else if (bullet) {
      endPara();
      endItem();
      item = bullet[1].trim();
    } else if (line.trim() === "" || line.trim() === "---") {
      endList();
      endPara();
    } else if (item !== null && /^\s/.test(line)) {
      item += ` ${line.trim()}`;
    } else {
      endList();
      para.push(line.trim());
    }
  }
  endList();
  endPara();
  return blocks;
}
