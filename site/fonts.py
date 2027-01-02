#!/usr/bin/env python3
"""Cuts the fonts of the website: python3 site/fonts.py <folder of the two packages>

The folder holds the unpacked npm packages @fontsource-variable/onest 6.0.2 and
@fontsource-variable/unbounded 6.0.2 (both OFL 1.1) as `onest` and `unbounded`.
Onest keeps its weight axis from 400 to 700, Unbounded is fixed at 500: the brand
book uses no other weight of it. Needs fonttools and brotli.
"""
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

OUT = Path(__file__).parent / "public/fonts"
LATIN = "U+0000-00FF,U+2000-206F,U+20AC,U+2116,U+2122,U+2212"
CYRILLIC = "U+0301,U+0400-045F,U+0490-0491,U+2116"
SIGNS = "U+2190-2193,U+2248"
HRYVNIA = "U+20B4"


def cut(source, name, unicodes, weight):
    font = TTFont(source)
    options = subset.Options(layout_features=["*"], flavor="woff2", notdef_outline=True)
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=subset.parse_unicodes(unicodes))
    subsetter.subset(font)
    font = instancer.instantiateVariableFont(font, {"wght": weight})
    font.flavor = "woff2"
    font.save(OUT / name)
    covered = sorted(font.getBestCmap())
    print(name, (OUT / name).stat().st_size, len(covered))


def main(folder):
    for family, prefix, weight in (("onest", "Onest", (400, 700)), ("unbounded", "Unbounded", 500)):
        files = Path(folder, family, "files")
        cut(files / f"{family}-latin-wght-normal.woff2", f"{prefix}-latin.woff2", LATIN, weight)
        cut(files / f"{family}-cyrillic-wght-normal.woff2", f"{prefix}-cyrillic.woff2", CYRILLIC, weight)
        cut(files / f"{family}-cyrillic-ext-wght-normal.woff2", f"{prefix}-hryvnia.woff2", HRYVNIA, weight)
        signs = "math" if family == "onest" else "extra"
        cut(files / f"{family}-{signs}-wght-normal.woff2", f"{prefix}-signs.woff2", SIGNS, weight)


if __name__ == "__main__":
    main(sys.argv[1])
