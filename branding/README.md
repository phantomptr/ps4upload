# PS4Upload brand

The PS4Upload mark is a PS4 Pro drawn the way PS5Upload's mark draws a PS5 Pro: black on a white
rounded tile, the three stacked slabs seen from the front corner, with the light bar and the
power button left white. The name is set in [Titan One](https://fonts.google.com/specimen/Titan+One)
(SIL Open Font License, [`fonts/TitanOne-OFL.txt`](fonts/TitanOne-OFL.txt); the font file is
[`fonts/TitanOne-Regular.ttf`](fonts/TitanOne-Regular.ttf)) and kept as outlines, so no font is
needed to use the files.

## Masters (SVG)

| File | Use |
| --- | --- |
| `icon.svg` | App icon: black mark on a white rounded tile |
| `icon-dark.svg` | White mark on a black tile |
| `icon-play.svg` | PS4Upload Play app icon: the mark with a play badge |
| `icon-minion.svg` | Minion's page: the mark with a browser-window badge (`engine/crates/ps4upload-engine/minion/icon.svg` is a copy) |
| `mark.svg`, `mark-white.svg` | The mark alone, transparent |
| `lockup-horizontal-black.svg`, `-white.svg` | Mark beside the name, transparent (made by the script below) |
| `lockup-stacked-black.svg`, `-white.svg` | Mark above the name, transparent (made by the script below) |

Use the black files on light backgrounds and the white files on dark ones.

## Images (`png/`)

Each master as PNG (icons and marks 1024 px wide, lockups 600 px high), plus
`github-social-preview.png` (1280×640, the repository's social preview: the white horizontal
lockup on black), `discord-server-icon.png` (512×512) and `discord-banner.png` (960×540).

## Changing the logo

Edit `icon.svg`, `icon-dark.svg`, `mark.svg` or `mark-white.svg`, then run:

```sh
python3 scripts/release/brand-assets.py    # the lockups and png/ (needs rsvg-convert, Pillow, fontTools)
cd client && npx tauri icon ../branding/png/icon-1024.png -o src-tauri/icons
cd .. && python3 scripts/release/phone-icons.py    # the Android and iPhone icons, so phones do not crop the logo
```

A new social preview also has to be uploaded by hand: the repository's Settings › General › Social
preview.
