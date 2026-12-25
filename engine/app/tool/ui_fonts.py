#!/usr/bin/env python3
"""Cuts the interface font «Virno Sans» out of IBM Plex Sans, the font of the brand book.

    pip install fonttools brotli
    npm pack @ibm/plex-sans && tar xzf ibm-plex-sans-*.tgz      (in an empty folder)
    python3 tool/ui_fonts.py <folder>/package                   (from engine/app)

IBM Plex Sans is under the SIL Open Font License 1.1 with the Reserved Font Name «Plex», so a
changed version must have another name: here it is «Virno Sans». What is changed:

* the weights 400, 600 and 700 (`DsFontWeight`), as TrueType files;
* the subset of `CHARACTERS`: Latin, Cyrillic, punctuation, currency, arrows, mathematics;
* the line metrics of Liberation Sans, so a line of text keeps the height the rows of the
  grids and the fields were measured for;
* the advance of the figures, `FIGURE_ADVANCE` (they are of one width in the font already): an
  amount is hardly wider than in Liberation Sans, for which the columns were measured;
* the signs of the keys ⌘ ⌥ ⇧ ⌃ ↵ and the marks ⋮ ⋯ ▾, which the font lacks (`SIGNS`).
"""
import sys
from pathlib import Path

import pathops
from fontTools import subset
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont

FONTS = Path(__file__).resolve().parent.parent / "assets" / "fonts"
FAMILY = "Virno Sans"
WEIGHTS = {400: "Regular", 600: "SemiBold", 700: "Bold"}

# Liberation Sans 2.1.5 in units of 1000 per em
ASCENT, DESCENT, LINE_GAP = 905, -212, 33
FIGURE_ADVANCE = {400: 584, 600: 594, 700: 600}
# the line of a drawn sign in every weight
SIGN_LINE = {400: 80, 600: 110, 700: 130}

CHARACTERS = [
    *range(0x20, 0x7F), *range(0xA0, 0x370), *range(0x400, 0x530), 0x1E9E,
    *range(0x2000, 0x2060), *range(0x20A0, 0x20D0), *range(0x2100, 0x2300),
    *range(0x2460, 0x2500), *range(0x25A0, 0x2600),
]

# character: (advance, lines, filled shapes) in the units of the font, y goes up
SIGNS = {
    0x2318: (820, [
        "M270 210H550V490H270Z",
        "M270 210V110A95 95 0 1 0 175 210Z", "M550 210H645A95 95 0 1 0 550 110Z",
        "M270 490H175A95 95 0 1 0 270 590Z", "M550 490V590A95 95 0 1 0 645 490Z",
    ], []),
    0x2325: (840, ["M80 620H290L550 80H760", "M500 620H760"], []),
    0x21E7: (760, ["M380 660L90 350H250V60H510V350H670Z"], []),
    0x2303: (620, ["M110 380L310 610L510 380"], []),
    0x21B5: (820, ["M720 620V300H140", "M330 500L130 300L330 100"], []),
    0x22EE: (300, [], ["M95 90h110v110h-110Z", "M95 295h110v110h-110Z", "M95 500h110v110h-110Z"]),
    0x22EF: (900, [], ["M95 295h110v110h-110Z", "M395 295h110v110h-110Z", "M695 295h110v110h-110Z"]),
    0x25BE: (560, [], ["M80 430H480L280 200Z"]),
}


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


def draw(font: TTFont, weight: int) -> None:
    """Adds [SIGNS] to the font."""
    order = font.getGlyphOrder()
    for code, (advance, lines, shapes) in SIGNS.items():
        whole = pathops.Path()
        for data in lines:
            path = pathops.Path()
            parse_path(data, path.getPen())
            path.stroke(SIGN_LINE[weight], pathops.LineCap.BUTT_CAP, pathops.LineJoin.MITER_JOIN, 4)
            path.convertConicsToQuads()
            whole.addPath(path)
        for data in shapes:
            parse_path(data, whole.getPen())
        whole.simplify(fix_winding=True, keep_starting_points=False)
        pen = TTGlyphPen(None)
        whole.draw(TransformPen(Cu2QuPen(pen, 1, reverse_direction=True), (1, 0, 0, 1, 0, 0)))
        name = f"uni{code:04X}"
        order.append(name)
        glyph = pen.glyph()
        font["glyf"][name] = glyph
        glyph.recalcBounds(font["glyf"])
        font["hmtx"][name] = (advance, glyph.xMin)
        for table in font["cmap"].tables:
            if table.isUnicode():
                table.cmap[code] = name
    font.setGlyphOrder(order)


def cut(package: Path, weight: int, style: str) -> None:
    font = TTFont(package / "fonts" / "complete" / "woff2" / f"IBMPlexSans-{style}.woff2")
    font.flavor = None
    options = subset.Options()
    options.layout_features = ["*"]
    options.name_IDs = ["*"]
    options.notdef_outline = True
    options.hinting = False
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=CHARACTERS)
    cutter.subset(font)
    cmap = font.getBestCmap()
    figures = [cmap[c] for c in range(0x30, 0x3A)]
    if len({font["hmtx"][name][0] for name in figures}) != 1:
        raise SystemExit("the figures of the font are not of one width")
    for name in figures:
        shift(font, name, FIGURE_ADVANCE[weight])
    draw(font, weight)

    hhea, os2 = font["hhea"], font["OS/2"]
    hhea.ascent, hhea.descent, hhea.lineGap = ASCENT, DESCENT, LINE_GAP
    os2.sTypoAscender, os2.sTypoDescender, os2.sTypoLineGap = ASCENT, DESCENT, LINE_GAP
    os2.usWinAscent, os2.usWinDescent = ASCENT, -DESCENT
    os2.usWeightClass = weight
    # without USE_TYPO_METRICS: every platform takes the same numbers
    os2.fsSelection = (os2.fsSelection & ~0b11100001) | (0x20 if weight == 700 else 0x40)
    font["head"].macStyle = 1 if weight == 700 else 0
    names = font["name"]
    file = f"{FAMILY.replace(' ', '')}-{style}"
    for record in list(names.names):
        text = {
            1: FAMILY, 2: style, 3: f"1.0;virno;{file}", 4: f"{FAMILY} {style}", 6: file,
            10: "A modified version of the font by IBM Corp.: a subset with the line metrics of Liberation Sans.",
        }.get(record.nameID)
        if text is not None:
            record.string = text
        elif record.nameID not in (0, 5, 9, 13, 14):
            names.names.remove(record)
    path = FONTS / f"{file}.ttf"
    font.save(path)
    print(path.name, path.stat().st_size, "bytes,", len(font.getBestCmap()), "characters")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    for value, name in WEIGHTS.items():
        cut(Path(sys.argv[1]), value, name)
    text = (Path(sys.argv[1]) / "LICENSE.txt").read_text(encoding="utf8")
    (FONTS / "LICENSE-OFL-VirnoSans.txt").write_text(text, encoding="utf8")
