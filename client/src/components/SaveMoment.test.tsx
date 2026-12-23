import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { SaveMoment } from "../api/engine";
import { MomentPicture, MomentWords } from "./SaveMoment";

const NAME = `${"0a".repeat(16)}.jpg`;
const FOLDER = "/home/me/save-backups/CUSA00001/20261223-010203-auto";
const moment: SaveMoment = { words: "Slot 1 · The Old Town", playSecs: 5400, picture: NAME, screenshot: true };
const picture = (m?: SaveMoment) => renderToStaticMarkup(<MomentPicture folder={FOLDER} moment={m} when="Dec 23, 01:02" />);
const words = (m?: SaveMoment) => renderToStaticMarkup(<MomentWords moment={m} />);

describe("a backup's moment", () => {
  it("shows the game's words, the play time and the picture", () => {
    expect(words(moment)).toContain("Slot 1 · The Old Town");
    expect(words(moment)).toContain("1h 30m");
    expect(picture(moment)).toContain(`/api/ps4/saves/backups/picture?folder=${encodeURIComponent(FOLDER)}&amp;name=${NAME}`);
    expect(picture(moment)).toContain('aria-label="Screenshot from around Dec 23, 01:02"');
    expect(picture({ ...moment, screenshot: false })).toContain("picture, Dec 23, 01:02");
  });

  it("shows only what there is: nothing for an older backup", () => {
    expect([picture(undefined), words(undefined)]).toEqual(["", ""]);
    expect(picture({ words: "x", screenshot: false })).toBe("");
    expect(words({ picture: NAME, screenshot: false })).toBe("");
    expect(words({ words: "Chapter 3", screenshot: false })).not.toContain("0m");
  });

  it("shows a game's markup as the text it is", () => {
    const html = words({ words: "<img src=x onerror=alert(1)>", screenshot: false });
    expect(html).toContain("&lt;img src=x onerror=alert(1)&gt;");
    expect(html).not.toContain("<img");
  });
});
