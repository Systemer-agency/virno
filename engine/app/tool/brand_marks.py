"""The marks of virno as SVG files: the word and the letter of the icons.

Draws the word «virno» and the letter «v» with the outlines of Inter Tight Bold, the font of the
headings (assets/fonts/InterTight-Bold.ttf, OFL 1.1), and writes

    assets/brand/logo.svg     the word: the menu, the login, «Про програму»
    assets/brand/icon.svg     the letter on the burgundy rounded square: the icons of the program
    web/favicon.svg           the same picture for the browser tab

Run from engine/app (needs fonttools), then tool/brand_outlines.py and tool/brand_icons.js:

    python3 tool/brand_marks.py
"""
from fontTools.pens.basePen import BasePen
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

FONT = 'assets/fonts/InterTight-Bold.ttf'
BURGUNDY = '#6C1021'
ORANGE = '#FE8A3D'
# The letters of the word stand closer than in running text, in units of the font per em.
TRACKING = -0.02


class Path(BasePen):
    """The outline as an SVG path of the commands M, L, C and Z in absolute coordinates: the ones
    brand_outlines.py and its test read. The curves of TrueType become cubic."""

    def __init__(self, glyphs, to):
        super().__init__(glyphs)
        self.to = to
        self.out = []

    def _put(self, command, *points):
        self.out.append(command + ' '.join(f'{v:g}' for p in points for v in self.to(p)))

    def _moveTo(self, p):
        self._put('M', p)

    def _lineTo(self, p):
        self._put('L', p)

    def _curveToOne(self, a, b, c):
        self._put('C', a, b, c)

    def _closePath(self):
        self.out.append('Z')


def word(font, text, height=None, box=None):
    """The path of [text] and its size: [height] units high, or inside the square [box] = (side,
    the share of the side the letters take), in its middle."""
    glyphs = font.getGlyphSet()
    names = [font.getBestCmap()[ord(c)] for c in text]
    tracking = TRACKING * font['head'].unitsPerEm

    def draw(pen):
        x = 0
        for name in names:
            glyphs[name].draw(TransformPen(pen, (1, 0, 0, 1, x, 0)))
            x += glyphs[name].width + tracking

    bounds = BoundsPen(glyphs)
    draw(bounds)
    left, bottom, right, top = bounds.bounds
    wide, high = right - left, top - bottom
    if box is None:
        scale, dx, dy = height / high, 0, 0
        size = (round(wide * scale, 1), height)
    else:
        side, share = box
        scale = side * share / max(wide, high)
        dx, dy = (side - wide * scale) / 2, (side - high * scale) / 2
        size = (side, side)
    path = Path(glyphs, lambda p: (
        round((p[0] - left) * scale + dx, 1), round((top - p[1]) * scale + dy, 1)))
    draw(path)
    return ''.join(path.out), size


def svg(size, body):
    w, h = (f'{v:g}' for v in size)
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">'
            f'<title>virno</title>{body}</svg>\n')


def main():
    font = TTFont(FONT)
    logo, size = word(font, 'virno', height=150)
    letter, square = word(font, 'v', box=(512, 0.56))
    icon = svg(square, f'<rect width="512" height="512" rx="116" fill="{BURGUNDY}"/>'
                       f'<path fill="{ORANGE}" d="{letter}"/>')
    files = {
        'assets/brand/logo.svg': svg(size, f'<path fill="{BURGUNDY}" d="{logo}"/>'),
        'assets/brand/icon.svg': icon,
        'web/favicon.svg': icon,
    }
    for name, text in files.items():
        with open(name, 'w', encoding='utf-8') as f:
            f.write(text)


if __name__ == '__main__':
    main()
