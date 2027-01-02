#!/usr/bin/env python3
"""Cuts the two interface fonts out of the fonts of the brand book.

    pip install fonttools brotli skia-pathops
    npm pack @expo-google-fonts/onest @expo-google-fonts/unbounded   (in an empty folder)
    for f in *.tgz; do mkdir "${f%.tgz}" && tar xzf "$f" -C "${f%.tgz}"; done
    python3 tool/ui_fonts.py <folder>                                (from engine/app)

«Virno Sans» is cut out of Onest and «Virno Display» out of Unbounded; both are under the SIL
Open Font License 1.1 without a reserved font name. What is changed:

* Virno Sans has the weights 400, 600 and 700 (`DsFontWeight`). Its 400 is the Medium of Onest:
  the Regular is too light for a table of 14 px. Virno Display has one weight, the Medium of
  Unbounded, declared as 700: a heading of the program is always `DsFontWeight.heading`;
* the subset of `CHARACTERS` (`DISPLAY_CHARACTERS` for the display font);
* the line metrics of Liberation Sans, so a line of text keeps the height the rows of the
  grids and the fields were measured for;
* the figures of Virno Sans are the tabular ones of Onest, with the advance `FIGURE_ADVANCE`: an
  amount is hardly wider than in Liberation Sans, for which the columns were measured;
* the signs of the keys ⌘ ⌥ ⇧ ⌃ ↵ and the marks ⋮ ⋯ ▾ (`SIGNS`), which the fonts lack or draw
  differently.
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
SANS, DISPLAY = "Virno Sans", "Virno Display"
# weight: (the style of the file, the source)
WEIGHTS = {
    400: ("Regular", "500Medium/Onest_500Medium.ttf"),
    600: ("SemiBold", "600SemiBold/Onest_600SemiBold.ttf"),
    700: ("Bold", "700Bold/Onest_700Bold.ttf"),
}
DISPLAY_SOURCE = "500Medium/Unbounded_500Medium.ttf"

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
# a heading and a large amount: Latin, the Cyrillic of Ukrainian and its neighbours, figures
DISPLAY_CHARACTERS = [
    *range(0x20, 0x7F), *range(0xA0, 0x100), *range(0x400, 0x460), 0x490, 0x491,
    *range(0x2010, 0x2040), 0x20AC, 0x20B4, 0x2116, 0x2122, 0x2190, 0x2192, 0x2212,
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


def tabular(font: TTFont) -> None:
    """Maps the figures to the tabular ones of the font (feature `tnum`)."""
    gsub = font["GSUB"].table
    swap = {}
    for record in gsub.FeatureList.FeatureRecord:
        if record.FeatureTag != "tnum":
            continue
        for index in record.Feature.LookupListIndex:
            for table in gsub.LookupList.Lookup[index].SubTable:
                swap.update(getattr(getattr(table, "ExtSubTable", table), "mapping", {}))
    for table in font["cmap"].tables:
        if table.isUnicode():
            for code in range(0x30, 0x3A):
                table.cmap[code] = swap.get(table.cmap[code], table.cmap[code])


def cut(source: Path, family: str, weight: int, style: str) -> None:
    font = TTFont(source)
    text = family == SANS
    if text:
        tabular(font)
    options = subset.Options()
    options.layout_features = ["ccmp", "locl", "kern", "mark", "mkmk", "case"]
    options.name_IDs = ["*"]
    options.notdef_outline = True
    options.hinting = False
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=CHARACTERS if text else DISPLAY_CHARACTERS)
    cutter.subset(font)
    if text:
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
    file = f"{family.replace(' ', '')}-{style}"
    origin = "Onest" if text else "Unbounded"
    for record in list(names.names):
        value = {
            1: family, 2: style, 3: f"2.0;virno;{file}", 4: f"{family} {style}", 6: file,
            10: f"A modified version of {origin}: a subset with the line metrics of Liberation Sans.",
        }.get(record.nameID)
        if value is not None:
            record.string = value
        elif record.nameID not in (0, 5, 9, 13, 14):
            names.names.remove(record)
    path = FONTS / f"{file}.ttf"
    font.save(path)
    print(path.name, path.stat().st_size, "bytes,", len(font.getBestCmap()), "characters")


def package(folder: Path, name: str) -> Path:
    """The unpacked package of the font [name]."""
    found = sorted(folder.glob(f"*{name}*/package"))
    if not found:
        raise SystemExit(f"no package of {name} in {folder}")
    return found[-1]


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    onest, unbounded = (package(Path(sys.argv[1]), n) for n in ("onest", "unbounded"))
    for value, (name, source) in WEIGHTS.items():
        cut(onest / source, SANS, value, name)
    cut(unbounded / DISPLAY_SOURCE, DISPLAY, 700, "Bold")
    for licence, origin in (("VirnoSans", onest), ("VirnoDisplay", unbounded)):
        text = (origin / "LICENSE_FONT").read_text(encoding="utf8")
        (FONTS / f"LICENSE-OFL-{licence}.txt").write_text(text, encoding="utf8")
