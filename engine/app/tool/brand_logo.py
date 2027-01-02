"""Draws the logo of virno: the master files of the brand book.

    pip install fonttools skia-pathops
    npm pack @expo-google-fonts/unbounded   (in an empty folder, then unpack as tool/ui_fonts.py says)
    python3 tool/brand_logo.py <folder>     (from engine/app)

The logo is the lowercase word «virno» in the voice of the headings. Its letters are Unbounded Bold,
set tighter, with corners a little softened; the first one is the check mark: one line with round
ends, as thick as the stem of a letter, whose long stroke stands above the «ı» in place of its dot.
Writes docs/brand/logos/virno; tool/brand_marks.py takes the client's files from there.

Coordinates: the small letters are 100 high, the baseline is y = 0, y grows downwards.
"""
import math
import sys
from pathlib import Path

import pathops
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

MASTER = Path(__file__).resolve().parents[3] / 'docs' / 'brand' / 'logos' / 'virno'
FONT = 'expo-google-fonts-unbounded-0.4.1/package/700Bold/Unbounded_700Bold.ttf'

INK, WHITE, GREEN, LIGHT, BLACK = '#17201A', '#FFFFFF', '#00A046', '#46DB7F', '#000000'

# the line of the check mark: the end of the short stroke, the turn, the end of the long one
LINE = ((15, -65), (57, -15), (125, -127))
THICK = 30
# for small sizes: a heavier line
SMALL = 38
# where the letters begin, the white after each of ı r n, and how soft the corners are
LETTERS_FROM, GAPS, SOFT = 132, (14, 10, 12, 0), 4
# the circle of four cubic curves
ROUND = 0.5522847


def check(thick):
    """The outline of the check mark: round ends, a round turn outside, a sharp one inside."""
    r = thick / 2
    a, b, c = LINE

    def unit(p, q):
        d = math.dist(p, q)
        return (q[0] - p[0]) / d, (q[1] - p[1]) / d

    def at(p, u, along, side):
        # [side] to the left of the direction [u] as seen on the screen
        return p[0] + u[0] * along + u[1] * side, p[1] + u[1] * along - u[0] * side

    def arc(p, u, v):
        """A curve round [p] from p + r·u to p + r·v, at most a quarter of a circle."""
        angle = math.acos(max(-1, min(1, u[0] * v[0] + u[1] * v[1])))
        k = 4 / 3 * math.tan(angle / 4)
        turn = 1 if u[0] * v[1] - u[1] * v[0] > 0 else -1
        tu, tv = (-u[1] * turn, u[0] * turn), (-v[1] * turn, v[0] * turn)
        return ('C', [(p[0] + r * (u[0] + k * tu[0]), p[1] + r * (u[1] + k * tu[1])),
                      (p[0] + r * (v[0] - k * tv[0]), p[1] + r * (v[1] - k * tv[1])),
                      (p[0] + r * v[0], p[1] + r * v[1])])

    u, v = unit(a, b), unit(b, c)
    left = lambda w: (w[1], -w[0])
    right = lambda w: (-w[1], w[0])
    back = lambda w: (-w[0], -w[1])
    # the inner corner: where the left sides of the two strokes meet
    half = math.acos(u[0] * v[0] + u[1] * v[1]) / 2
    inner = at(b, u, -r * math.tan(half), r)
    middle = (right(u)[0] + right(v)[0], right(u)[1] + right(v)[1])
    size = math.hypot(*middle)
    middle = (middle[0] / size, middle[1] / size)
    return [
        ('M', [at(a, u, 0, r)]), ('L', [inner]), ('L', [at(c, v, 0, r)]),
        arc(c, left(v), v), arc(c, v, right(v)),
        ('L', [at(b, v, 0, -r)]), arc(b, right(v), middle), arc(b, middle, right(u)),
        ('L', [at(a, u, 0, -r)]), arc(a, right(u), back(u)), arc(a, back(u), left(u)), ('Z', []),
    ]


def letters(font):
    """«ırno»: the glyphs by the white between them, the corners softened."""
    glyphs, names = font.getGlyphSet(), font.getBestCmap()
    scale = 100 / font['OS/2'].sxHeight
    x, out = LETTERS_FROM, []
    for char, gap in zip('ırno', GAPS):
        glyph = pathops.Path()
        if char == 'ı':
            # the plain stem: the one of the font has a notch for its dot
            stem = font['glyf'][names[ord('l')]]
            width, pen = (stem.xMax - stem.xMin) * scale, glyph.getPen()
            pen.moveTo((0, 0))
            for p in ((width, 0), (width, -100), (0, -100)):
                pen.lineTo(p)
            pen.closePath()
        else:
            glyphs[names[ord(char)]].draw(
                TransformPen(glyph.getPen(glyphSet=glyphs), (scale, 0, 0, -scale, 0, 0)))
            glyph.simplify()
        left, _, right, _ = glyph.bounds
        moved = pathops.Path()
        glyph.draw(TransformPen(moved.getPen(), (1, 0, 0, 1, x - left, 0)))
        out += segments(moved)
        x += right - left + gap
    return out


def segments(path):
    """The contours as M, L, C, Z with every corner of two sides rounded by [SOFT]."""
    out = []
    for contour in path.contours:
        sides, at, start = [], None, None
        for verb, points in contour.segments:
            if verb == 'moveTo':
                at = start = points[0]
            elif verb == 'lineTo':
                if math.dist(at, points[0]) > 0.01:
                    sides.append((at, points[0]))
                at = points[0]
            elif verb == 'qCurveTo':
                offs = list(points[:-1])
                for i, off in enumerate(offs):
                    end = points[-1] if i == len(offs) - 1 else (
                        (off[0] + offs[i + 1][0]) / 2, (off[1] + offs[i + 1][1]) / 2)
                    sides.append((at, tuple(p + 2 / 3 * (o - p) for p, o in zip(at, off)),
                                  tuple(e + 2 / 3 * (o - e) for e, o in zip(end, off)), end))
                    at = end
            elif verb == 'curveTo':
                sides.append((at, *points))
                at = points[-1]
            elif verb in ('closePath', 'endPath') and math.dist(at, start) > 0.01:
                sides.append((at, start))
                at = start
        out += rounded(sides)
    return out


def cut(side, t, tail):
    """The part of a side before (or, for [tail], after) its parameter [t]."""
    points, first, last = list(side), [side[0]], [side[-1]]
    while len(points) > 1:
        points = [tuple(a + t * (b - a) for a, b in zip(p, q)) for p, q in zip(points, points[1:])]
        first.append(points[0])
        last.insert(0, points[-1])
    return tuple(last if tail else first)


def length(side):
    return sum(math.dist(p, q) for p, q in zip(side, side[1:]))


def rounded(sides):
    n, corner = len(sides), []
    for i, side in enumerate(sides):
        before = sides[i - 1]
        a = math.atan2(before[-1][1] - before[-2][1], before[-1][0] - before[-2][0])
        b = math.atan2(side[1][1] - side[0][1], side[1][0] - side[0][0])
        turn = abs((b - a + math.pi) % (2 * math.pi) - math.pi)
        # only outer corners (a straight side meets another at 45° or more)
        outer = math.sin(b - a) * area(sides) > 0
        corner.append(turn > math.radians(45) and outer)
    parts = []
    for i, side in enumerate(sides):
        if corner[i]:
            side = cut(side, min(0.45, SOFT / length(side)), True)
        if corner[(i + 1) % n]:
            side = cut(side, 1 - min(0.45, SOFT / length(side)), False)
        parts.append(side)
    out = [('M', [parts[0][0]])]
    for i, side in enumerate(parts):
        out.append(('L', [side[1]]) if len(side) == 2 else ('C', list(side[1:])))
        if corner[(i + 1) % n]:
            tip, end = sides[i][-1], parts[(i + 1) % n][0]
            out.append(('C', [tuple(p + ROUND * (q - p) for p, q in zip(side[-1], tip)),
                              tuple(p + ROUND * (q - p) for p, q in zip(end, tip)), end]))
    return out + [('Z', [])]


def area(sides):
    return sum(s[0][0] * s[-1][1] - s[-1][0] * s[0][1] for s in sides)


def box(path):
    """The box of an outline, from points along its curves."""
    points, at = [], None
    for command, p in path:
        if command == 'C':
            points += [cut((at, *p), t / 64, False)[-1] for t in range(65)]
        else:
            points += p
        at = p[-1] if p else at
    xs, ys = zip(*points)
    return min(xs), min(ys), max(xs), max(ys)


def placed(path, scale, dx, dy):
    number = lambda v: f'{round(v, 2) + 0:g}'
    return ''.join(command + ' '.join(f'{number(x * scale + dx)} {number(y * scale + dy)}'
                                      for x, y in points) for command, points in path)


def svg(name, width, height, body):
    (MASTER / f'{name}.svg').write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:g} {height:g}" role="img">'
        f'<title>virno</title>{body}</svg>\n', encoding='utf-8')


def main():
    word, mark, heavy = letters(TTFont(Path(sys.argv[1]) / FONT)), check(THICK), check(SMALL)
    a, b = box(word), box(mark)
    left, top, right, bottom = min(a[0], b[0]), min(a[1], b[1]), max(a[2], b[2]), max(a[3], b[3])
    scale = 2
    width, height = round((right - left) * scale, 1), round((bottom - top) * scale, 1)
    place = lambda path: placed(path, scale, -left * scale, -top * scale)
    for name, ink, tick in (('virno-logo', INK, GREEN), ('virno-logo-na-temnomu', WHITE, LIGHT),
                            ('virno-logo-na-zelenomu', INK, WHITE),
                            ('virno-logo-chorne', INK, INK), ('virno-logo-bile', WHITE, WHITE)):
        svg(name, width, height, f'<path fill="{ink}" d="{place(word)}"/>'
                                 f'<path fill="{tick}" d="{place(mark)}"/>')
    svg('virno-bez-halochky', width, height, f'<path fill="{INK}" d="{place(word)}"/>')
    for name, path, fill in (('halochka', mark, GREEN), ('halochka-bila', mark, WHITE),
                             ('halochka-dribna', heavy, GREEN)):
        x0, y0, x1, y1 = box(path)
        k = 96 / (y1 - y0)
        svg(name, round((x1 - x0) * k, 1), 96,
            f'<path fill="{fill}" d="{placed(path, k, -x0 * k, -y0 * k)}"/>')
    for name, path, ground, fill, size in (('ikonka', mark, GREEN, WHITE, 300),
                                           ('ikonka-temna', mark, INK, LIGHT, 300),
                                           ('favicon', heavy, GREEN, WHITE, 340)):
        x0, y0, x1, y1 = box(path)
        k = size / max(x1 - x0, y1 - y0)
        svg(name, 512, 512, f'<rect width="512" height="512" rx="144" fill="{ground}"/><path fill="{fill}" '
            f'd="{placed(path, k, 256 - (x0 + x1) / 2 * k, 256 - (y0 + y1) / 2 * k)}"/>')


if __name__ == '__main__':
    main()
