#!/usr/bin/env python3
"""Cuts the static weights of the interface font out of the variable Inter Tight.

    pip install fonttools
    curl -LO "https://raw.githubusercontent.com/google/fonts/main/ofl/intertight/InterTight%5Bwght%5D.ttf"
    python3 tool/ui_fonts.py "InterTight[wght].ttf"      (from engine/app)

What it changes in the font (a Modified Version under the OFL; the font has no Reserved
Font Name):

* the weights 400, 500, 600 and 700 as static files (`DsFontWeight`);
* the subset of `CHARACTERS`: Latin, Cyrillic, punctuation, currency, arrows, mathematics;
* the line metrics of Liberation Sans, so a line of text keeps the height the rows of the
  grids and the fields were measured for;
* tabular figures (`tnum`) of the advance `FIGURE_ADVANCE`, narrower than the font's own: an
  amount is not wider than in Liberation Sans, for which the columns were measured.
"""
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

FONTS = Path(__file__).resolve().parent.parent / "assets" / "fonts"
WEIGHTS = {400: "Regular", 500: "Medium", 600: "SemiBold", 700: "Bold"}

# Liberation Sans 2.1.5, 2048 units per em
ASCENT, DESCENT, LINE_GAP = 1854, -434, 67
# «1 234 567,89» in a regular weight is as wide as in Liberation Sans with the tracking
# Material gave it; a heavier figure needs a little more, or its neighbours touch
FIGURE_ADVANCE = {400: 1196, 500: 1206, 600: 1222, 700: 1244}

CHARACTERS = [
    *range(0x20, 0x7F), *range(0xA0, 0x370), *range(0x400, 0x530), 0x1E9E,
    *range(0x2000, 0x2060), *range(0x20A0, 0x20D0), *range(0x2100, 0x2300),
    *range(0x2460, 0x2500), *range(0x25A0, 0x2600),
]


def tabular(font: TTFont) -> set[str]:
    """The glyphs of the figures of the feature `tnum`."""
    gsub, cmap = font["GSUB"].table, font.getBestCmap()
    digits = {cmap[c] for c in range(0x30, 0x3A)}
    found: set[str] = set()
    for record in gsub.FeatureList.FeatureRecord:
        if record.FeatureTag != "tnum":
            continue
        for index in record.Feature.LookupListIndex:
            for table in gsub.LookupList.Lookup[index].SubTable:
                table = getattr(table, "ExtSubTable", table)
                mapping = getattr(table, "mapping", {})
                found |= {mapping[d] for d in digits if d in mapping}
    return found


def shift(font: TTFont, name: str, advance: int) -> None:
    """Gives the glyph [name] the [advance], its outline kept in the middle."""
    glyf, hmtx = font["glyf"], font["hmtx"]
    old, _ = hmtx[name]
    dx = (advance - old) // 2
    glyph = glyf[name]
    if glyph.isComposite():
        for part in glyph.components:
            part.x += dx
    elif glyph.numberOfContours > 0:
        glyph.coordinates.translate((dx, 0))
    glyph.recalcBounds(glyf)
    hmtx[name] = (advance, getattr(glyph, "xMin", 0))


def cut(source: str, weight: int, style: str) -> None:
    font = TTFont(source)
    font = instancer.instantiateVariableFont(font, {"wght": weight}, updateFontNames=False)
    options = subset.Options()
    options.layout_features = ["*"]
    options.name_IDs = ["*"]
    options.notdef_outline = True
    options.hinting = False
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=CHARACTERS)
    cutter.subset(font)
    figures = tabular(font)
    if len(figures) != 10:
        raise SystemExit(f"tnum: 10 figures expected, {len(figures)} found")
    for name in sorted(figures):
        shift(font, name, FIGURE_ADVANCE[weight])

    hhea, os2 = font["hhea"], font["OS/2"]
    hhea.ascent, hhea.descent, hhea.lineGap = ASCENT, DESCENT, LINE_GAP
    os2.sTypoAscender, os2.sTypoDescender, os2.sTypoLineGap = ASCENT, DESCENT, LINE_GAP
    os2.usWeightClass = weight
    # without USE_TYPO_METRICS: every platform takes the same numbers
    os2.fsSelection = (os2.fsSelection & ~0b1100001) | (0x20 if weight == 700 else 0x40)
    font["head"].macStyle = 1 if weight == 700 else 0
    for record in list(font["name"].names):
        text = {
            1: "Inter Tight", 2: style, 3: f"3.004;RSMS;InterTight-{style}",
            4: f"Inter Tight {style}", 6: f"InterTight-{style}",
        }.get(record.nameID)
        if text is not None:
            record.string = text
        elif record.nameID in (16, 17, 25):
            font["name"].names.remove(record)
    path = FONTS / f"InterTight-{style}.ttf"
    font.save(path)
    print(path.name, path.stat().st_size, "bytes,", len(font.getBestCmap()), "characters")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    for value, name in WEIGHTS.items():
        cut(sys.argv[1], value, name)
