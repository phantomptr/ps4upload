#!/usr/bin/env python3
"""Render every PS4Upload logo image from the masters in branding/.

The masters are SVG: the app icon (branding/icon.svg, icon-dark.svg) and the bare mark
(branding/mark.svg, mark-white.svg), drawn by hand. This script makes the rest from them:

  branding/lockup-horizontal-black.svg, -white.svg   the mark beside the name
  branding/lockup-stacked-black.svg, -white.svg      the mark above the name
        The name, "PS4UPLOAD", is set in Titan One (branding/fonts/TitanOne-Regular.ttf, SIL Open
        Font License: branding/fonts/TitanOne-OFL.txt) and written as outlines, so the lockups
        need no font to use.
  branding/png/   icon-1024.png, icon-dark-1024.png, mark-1024.png, mark-white-1024.png,
                  lockup-{horizontal,stacked}-{black,white}.png (600 px high),
                  github-social-preview.png (1280x640, the repository's social preview),
                  discord-server-icon.png (512x512) and discord-banner.png (960x540)

  apps/play/tools/ps4/icon0.png                  PS4Upload Play's tile on a PS4, from icon-play.svg
  apps/minion/sce_sys/icon0.png, pic1.png        PS4Upload Minion's tile on a PS4, from
                                                 icon-minion.svg, and its plain dark background
  engine/crates/ps4upload-engine/minion/icon.svg  Minion's icon, a copy of icon-minion.svg

The app's own icons are made from png/icon-1024.png by `npx tauri icon` (branding/README.md).

Needs rsvg-convert (brew install librsvg / apt install librsvg2-bin), Pillow and fontTools
(pip install pillow fonttools). Run it again whenever a master changes:

  python3 scripts/release/brand-assets.py
"""
import re
import subprocess
import sys
import tempfile
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
B = ROOT / "branding"
PNG = B / "png"
FONT = B / "fonts" / "TitanOne-Regular.ttf"
NAME = "PS4UPLOAD"
BLACK = (11, 11, 12, 255)
INK = {"black": "#141416", "white": "#ffffff"}

# Proportions, in units of the mark master's viewBox height, kept from the first social preview
# (#70): the name's capitals are 0.385 of the mark's drawn height (its shadow included), and the
# space between mark and name 0.2 of it. The viewBox has a little room around the drawing, hence
# the smaller numbers here.
H_CAP, H_GAP = 0.364, 0.141
# Stacked: the name under the mark, a little larger against the mark's width.
S_CAP, S_GAP = 0.42, 0.24
PAD = 20


def mark_parts(colour: str) -> tuple[tuple[float, float, float, float], str]:
    """The mark master's viewBox (x, y, w, h) and its drawing (the SVG's inner markup)."""
    svg = (B / ("mark.svg" if colour == "black" else "mark-white.svg")).read_text()
    vb = tuple(float(v) for v in re.search(r'viewBox="([^"]+)"', svg).group(1).split())
    inner = svg[svg.index(">") + 1 : svg.rindex("</svg>")].strip()
    return vb, inner


def name_path(cap: float) -> tuple[str, float]:
    """NAME as one SVG path whose capitals are `cap` high, top-left at (0, 0); and its width."""
    font = TTFont(FONT)
    glyphs = font.getGlyphSet()
    cmap = font.getBestCmap()
    hmtx = font["hmtx"]
    cap_height = font["OS/2"].sCapHeight
    k = cap / cap_height
    pen = SVGPathPen(glyphs)
    names = [cmap[ord(c)] for c in NAME]
    # The name starts at the first letter's ink, not before its left side bearing.
    x = -hmtx[names[0]][1] * k
    for g in names:
        # Font units have y up; the SVG has y down, with the capitals' top at 0.
        glyphs[g].draw(TransformPen(pen, (k, 0, 0, -k, x, cap)))
        x += hmtx[g][0] * k
    # The name ends at the last letter's ink, not after its right side bearing.
    last = font["glyf"][names[-1]]
    width = x - (hmtx[names[-1]][0] - last.xMax) * k
    return pen.getCommands(), width


def lockup(colour: str, stacked: bool) -> str:
    (vx, vy, vw, vh), inner = mark_parts(colour)
    cap = vh * (S_CAP if stacked else H_CAP)
    gap = vh * (S_GAP if stacked else H_GAP)
    text, tw = name_path(cap)
    if stacked:
        w = max(vw, tw) + 2 * PAD
        h = vh + gap + cap + 2 * PAD
        mx, my = (w - vw) / 2, PAD
        tx, ty = (w - tw) / 2, PAD + vh + gap
    else:
        w = vw + gap + tw + 2 * PAD
        h = vh + 2 * PAD
        mx, my = PAD, PAD
        tx, ty = PAD + vw + gap, PAD + (vh - cap) / 2
    r = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {r(w)} {r(h)}" width="{r(w)}" height="{r(h)}">'
        f'<svg x="{r(mx)}" y="{r(my)}" width="{r(vw)}" height="{r(vh)}" viewBox="{r(vx)} {r(vy)} {r(vw)} {r(vh)}">'
        f"{inner}</svg>"
        f'<path transform="translate({r(tx)} {r(ty)})" d="{text}" fill="{INK[colour]}"/>'
        "</svg>\n"
    )


def render(svg: Path, out: Path, *, w: int | None = None, h: int | None = None) -> Path:
    """Render an SVG file to a PNG at the given width or height."""
    args = ["rsvg-convert", str(svg), "-o", str(out)]
    if w:
        args += ["-w", str(w)]
    if h:
        args += ["-h", str(h)]
    subprocess.run(args, check=True)
    return out


def card(size: tuple[int, int], art: Image.Image, width_share: float) -> Image.Image:
    """`art`'s ink centred on black, `width_share` of the card's width (or less, to fit its
    height)."""
    art = art.crop(art.getbbox())
    canvas = Image.new("RGBA", size, BLACK)
    k = min(size[0] * width_share / art.width, size[1] * 0.8 / art.height)
    fitted = art.resize((round(art.width * k), round(art.height * k)), Image.LANCZOS)
    canvas.alpha_composite(fitted, ((size[0] - fitted.width) // 2, (size[1] - fitted.height) // 2))
    return canvas.convert("RGB")


def main() -> None:
    PNG.mkdir(parents=True, exist_ok=True)
    for shape in ("horizontal", "stacked"):
        for colour in ("black", "white"):
            (B / f"lockup-{shape}-{colour}.svg").write_text(lockup(colour, shape == "stacked"))

    for name in ("icon", "icon-dark", "icon-play"):
        render(B / f"{name}.svg", PNG / f"{name}-1024.png", w=1024)
    for name in ("mark", "mark-white"):
        render(B / f"{name}.svg", PNG / f"{name}-1024.png", w=1024)
    for shape in ("horizontal", "stacked"):
        for colour in ("black", "white"):
            render(B / f"lockup-{shape}-{colour}.svg", PNG / f"lockup-{shape}-{colour}.png", h=600)

    # GitHub's social preview and Discord's server icon and banner: white on black, which reads
    # on both services' dark themes. Discord crops the server icon to a circle: the mark stays
    # well inside it.
    with tempfile.TemporaryDirectory() as tmp:
        wide = Image.open(render(B / "lockup-horizontal-white.svg", Path(tmp) / "wide.png", h=1200)).convert("RGBA")
        mark = Image.open(render(B / "mark-white.svg", Path(tmp) / "mark.png", w=1200)).convert("RGBA")
    card((1280, 640), wide, 0.725).save(PNG / "github-social-preview.png", optimize=True)
    card((960, 540), wide, 0.7).save(PNG / "discord-banner.png", optimize=True)
    card((512, 512), mark, 0.6).save(PNG / "discord-server-icon.png", optimize=True)
    # PS4Upload Play's tile on a PS4: the play icon with a "PS4" tag (the PS5 one: make-art.py).
    play = ROOT / "apps/play/tools"
    with tempfile.TemporaryDirectory() as tmp:
        icon = Image.open(PNG / "icon-play-1024.png").convert("RGBA")
        flat = Image.new("RGBA", icon.size, (255, 255, 255, 255))
        flat.alpha_composite(icon)
        flat.convert("RGB").save(Path(tmp) / "flat.png")
        args = [sys.executable, str(play / "assets/tag-icon.py"), str(Path(tmp) / "flat.png")]
        subprocess.run([*args, str(play / "ps4/icon0.png"), "PS4"], check=True)
    # PS4Upload Minion's tile on a PS4: the Minion icon with the same "PS4" tag, and a plain dark
    # background for its home-screen page (pic1.png, 1920x1080).
    with tempfile.TemporaryDirectory() as tmp:
        icon = Image.open(render(B / "icon-minion.svg", Path(tmp) / "minion.png", w=1024)).convert("RGBA")
        flat = Image.new("RGBA", icon.size, (255, 255, 255, 255))
        flat.alpha_composite(icon)
        flat.convert("RGB").save(Path(tmp) / "flat.png")
        minion_sys = ROOT / "apps/minion/sce_sys"
        minion_sys.mkdir(parents=True, exist_ok=True)
        args = [sys.executable, str(play / "assets/tag-icon.py"), str(Path(tmp) / "flat.png")]
        subprocess.run([*args, str(minion_sys / "icon0.png"), "PS4"], check=True)
    Image.new("RGB", (1920, 1080), BLACK[:3]).save(minion_sys / "pic1.png", optimize=True)
    # Minion's page shows its icon (the engine builds without this folder, so it has a copy).
    minion = (B / "icon-minion.svg").read_text()
    (ROOT / "engine/crates/ps4upload-engine/minion/icon.svg").write_text(minion)
    print("brand assets written")


if __name__ == "__main__":
    main()
