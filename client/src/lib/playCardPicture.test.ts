import { describe, expect, it, vi } from "vitest";

import { cardSize, drawCard, type CardText } from "./playCardPicture";

/** A canvas stand-in: each letter is 8 wide, and what is written is kept. */
function stub() {
  const written: { text: string; x: number; align: string }[] = [];
  const g = {
    textAlign: "",
    direction: "",
    measureText: (t: string) => ({ width: Array.from(t).length * 8 }),
    fillText(text: string, x: number) {
      written.push({ text: text.replace(/[\u2068\u2069]/g, ""), x, align: g.textAlign });
    },
    createLinearGradient: () => ({ addColorStop: vi.fn() }),
    drawImage: vi.fn(),
  } as Record<string, unknown> & { textAlign: string; direction: string; drawImage: ReturnType<typeof vi.fn> };
  for (const f of ["fillRect", "beginPath", "moveTo", "arcTo", "closePath", "clip", "fill", "save", "restore"]) g[f] = vi.fn();
  return { g, written, ctx: g as unknown as CanvasRenderingContext2D };
}

const text = (over: Partial<CardText> = {}): CardText => ({
  head: "My PS4 so far",
  total: "13h 0m",
  sub: "Games played: 2",
  rows: [
    { name: "A long adventure", time: "10h 0m", share: 1, icon: {} as CanvasImageSource },
    { name: "N".repeat(200), time: "3h 0m", share: 0.3 },
  ],
  foot: "PS4Upload",
  rtl: false,
  ...over,
});

describe("the play time card as a picture", () => {
  it("has what the card has, a long name cut, letters where there is no icon", () => {
    const { ctx, written, g } = stub();
    drawCard(ctx, text());
    const all = written.map((w) => w.text);
    expect(all).toEqual(expect.arrayContaining(["My PS4 so far", "13h 0m", "Games played: 2", "A long adventure", "10h 0m", "PS4Upload"]));
    const long = all.find((t) => t.startsWith("NNN"))!;
    expect(long.endsWith("…")).toBe(true);
    expect(long.length * 8).toBeLessThan(cardSize(2).width);
    expect(g.drawImage).toHaveBeenCalledTimes(1);
    expect(all.filter((t) => t === "NN")).toHaveLength(1);
  });

  it("starts from the right where reading does", () => {
    const { ctx, written, g } = stub();
    drawCard(ctx, text({ rtl: true }));
    expect(g.direction).toBe("rtl");
    expect(written[0]).toEqual({ text: "My PS4 so far", x: cardSize(2).width - 24, align: "start" });
  });

  it("grows with its rows", () => {
    expect(cardSize(5).height).toBeGreaterThan(cardSize(1).height);
  });
});
