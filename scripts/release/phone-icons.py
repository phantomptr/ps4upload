#!/usr/bin/env python3
"""Make the Android and iPhone app icons from the logo (branding/png/mark-1024.png).

Android crops an icon to its own shape (a circle on many phones): only the middle 66 of the
layer's 108 dp is sure to show, so the logo stays inside that circle. An iPhone rounds the
corners of an opaque square itself. `npx tauri icon` knows neither and cuts the logo's sides
off, so run this after it:  python3 scripts/release/phone-icons.py   (needs Pillow)
"""
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
MARK = ROOT / "branding/png/mark-1024.png"
ANDROID = ROOT / "client/src-tauri/icons/android"
IOS = ROOT / "client/src-tauri/icons/ios"

DENSITIES = {"mdpi": 1.0, "hdpi": 1.5, "xhdpi": 2.0, "xxhdpi": 3.0, "xxxhdpi": 4.0}
WHITE = (255, 255, 255, 255)
CLEAR = (0, 0, 0, 0)
# The logo's width, as a share of the icon's side.
ADAPTIVE, SQUARE, ROUND, IPHONE = 0.50, 0.74, 0.66, 0.70

ADAPTIVE_XML = """<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
  <background android:drawable="@color/ic_launcher_background"/>
  <foreground android:drawable="@mipmap/ic_launcher_foreground"/>
  <monochrome android:drawable="@mipmap/ic_launcher_foreground"/>
</adaptive-icon>
"""


def logo() -> Image.Image:
    """The logo alone, cropped. Its white details are see-through, so they show in one colour too."""
    im = Image.open(MARK).convert("RGBA")
    dark = im.convert("RGB").convert("L").point(lambda v: 255 - v)
    im.putalpha(ImageChops.multiply(im.getchannel("A"), dark))
    flat = Image.new("RGBA", im.size, (20, 20, 22, 255))
    flat.putalpha(im.getchannel("A").point(lambda v: min(255, round(v * 255 / 235))))
    box = flat.getchannel("A").point(lambda v: 255 if v > 8 else 0).getbbox()
    assert box, "the logo is empty"
    return flat.crop(box)


def icon(base: Image.Image, mark: Image.Image, share: float) -> Image.Image:
    k = base.width * share / mark.width
    m = mark.resize((max(1, round(mark.width * k)), max(1, round(mark.height * k))), Image.LANCZOS)
    base.alpha_composite(m, ((base.width - m.width) // 2, (base.height - m.height) // 2))
    return base


def shape(side: int, draw: str) -> Image.Image:
    """A white tile or disc, drawn large and shrunk so its edge is smooth."""
    big = side * 4
    im = Image.new("L", (big, big), 0)
    d = ImageDraw.Draw(im)
    if draw == "disc":
        d.ellipse((0, 0, big - 1, big - 1), fill=255)
    else:
        d.rounded_rectangle((0, 0, big - 1, big - 1), radius=round(big * 0.18), fill=255)
    out = Image.new("RGBA", (side, side), WHITE)
    out.putalpha(im.resize((side, side), Image.LANCZOS))
    return out


def main() -> None:
    mark = logo()
    for name, k in DENSITIES.items():
        d = ANDROID / f"mipmap-{name}"
        layer, side = round(108 * k), round(48 * k)
        icon(Image.new("RGBA", (layer, layer), CLEAR), mark, ADAPTIVE).save(d / "ic_launcher_foreground.png")
        icon(shape(side, "tile"), mark, SQUARE).save(d / "ic_launcher.png")
        icon(shape(side, "disc"), mark, ROUND).save(d / "ic_launcher_round.png")
    for name in ("ic_launcher", "ic_launcher_round"):
        (ANDROID / "mipmap-anydpi-v26" / f"{name}.xml").write_text(ADAPTIVE_XML)
    icons = sorted(IOS.glob("AppIcon-*.png"))
    for p in icons:
        with Image.open(p) as old:
            side = old.width
        # No see-through part: an iPhone draws it black.
        icon(Image.new("RGBA", (side, side), WHITE), mark, IPHONE).convert("RGB").save(p)
    print(f"Android icons, and {len(icons)} iPhone icons")


if __name__ == "__main__":
    main()
