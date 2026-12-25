"""The marks of virno as SVG files of the client, from the master files of the brand book.

The logo is the word «virno» whose letter «v» is a green check mark
(docs/brand/logos/halochka-litera). Reads its master files and writes

    assets/brand/logo.svg         the word, two paths (the letters, then the check mark), cut to its
                                  outline: the menu, the login, «Про програму»
    assets/brand/icon.svg         the white check mark on the green rounded square: the icons of the program
    assets/brand/icon-small.svg   the same with a heavier mark (symbol-small.svg), for 48 px and less
    web/favicon.svg               the small picture for the browser tab
    web/index.html                the logo of the start screen: the letters in the colour of its text,
                                  the check mark in the colour of its class `tick`

Run from engine/app, then tool/brand_outlines.py and tool/brand_icons.js:

    python3 tool/brand_marks.py
"""
import re

MASTER = '../../docs/brand/logos/halochka-litera'
GREEN = '#00A046'
WHITE = '#FFFFFF'
# The shift of the mark on the square to the right, a share of its width.
LEAN = 0.03
# The height of the logo in its own units.
HEIGHT = 150
# The logo inside the start screen of web/index.html.
START = '<svg viewBox="0 0 {width:g} {height}" aria-hidden="true">{paths}\n    </svg>'


def segments(d):
    """The segments of a path of the absolute commands M, L, C and Z: (command, points)."""
    out = []
    for command, numbers in re.findall(r'([A-Za-z])([^A-Za-z]*)', d):
        if command not in 'MLCZ':
            raise SystemExit(f'a command the marks do not use: {command}')
        n = [float(v) for v in re.findall(r'-?\d+\.?\d*', numbers)]
        out.append((command, list(zip(n[::2], n[1::2]))))
    return out


def bounds(path):
    """The box of the drawn outline (the ends and the extremes of the curves, not their handles)."""
    xs, ys, at = [], [], None
    for command, points in path:
        if command == 'C':
            for axis, seen in ((0, xs), (1, ys)):
                a, b, c, e = (p[axis] for p in [at, *points])
                value = lambda t: ((1 - t) ** 3 * a + 3 * (1 - t) ** 2 * t * b
                                   + 3 * (1 - t) * t * t * c + t ** 3 * e)
                # The derivative is a quadratic: its roots inside the curve are the extremes.
                q, r, s = -a + 3 * b - 3 * c + e, 2 * (a - 2 * b + c), b - a
                if abs(q) < 1e-9:
                    roots = [-s / r] if r else []
                else:
                    disc = r * r - 4 * q * s
                    roots = [(-r + k * disc ** 0.5) / (2 * q) for k in (1, -1)] if disc >= 0 else []
                seen += [value(t) for t in roots if 0 < t < 1]
        if points:
            at = points[-1]
            xs.append(at[0])
            ys.append(at[1])
    return min(xs), min(ys), max(xs), max(ys)


def drawn(path, scale, dx, dy):
    """The path moved by [dx], [dy] and scaled, one decimal."""
    def number(v):
        return f'{round(v, 1) + 0:g}'
    return ''.join(
        command + ' '.join(f'{number((x + dx) * scale)} {number((y + dy) * scale)}' for x, y in points)
        for command, points in path)


def paths(name):
    with open(f'{MASTER}/{name}.svg', encoding='utf-8') as f:
        return [segments(d) for d in re.findall(r'<path [^>]*?d="([^"]*)"', f.read())]


def svg(w, h, body):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:g} {h:g}">'
            f'<title>virno</title>{body}</svg>\n')


def icon(mark, share):
    """The check mark on the rounded square; its larger side takes [share] of the square. The long
    arm is light and the foot is heavy, so the mark stands [LEAN] to the right of the middle."""
    left, top, right, bottom = bounds(mark)
    scale = 512 * share / max(right - left, bottom - top)
    dx = (512 / scale - (left + right)) / 2 + LEAN * (right - left)
    dy = (512 / scale - (top + bottom)) / 2
    return svg(512, 512, f'<rect width="512" height="512" rx="115" fill="{GREEN}"/>'
                         f'<path fill="{WHITE}" d="{drawn(mark, scale, dx, dy)}"/>')


def main():
    letters, mark = paths('logo')
    boxes = [bounds(letters), bounds(mark)]
    left, top = (min(b[i] for b in boxes) for i in (0, 1))
    right, bottom = (max(b[i] for b in boxes) for i in (2, 3))
    scale = HEIGHT / (bottom - top)
    ink = re.findall(r'<path fill="(#\w+)"', open(f'{MASTER}/logo.svg', encoding='utf-8').read())
    logo = svg(round((right - left) * scale, 1), HEIGHT, ''.join(
        f'<path fill="{fill}" d="{drawn(p, scale, -left, -top)}"/>'
        for fill, p in zip(ink, (letters, mark))))
    heavy, = paths('symbol-small')
    small = icon(heavy, 0.68)
    files = {
        'assets/brand/logo.svg': logo,
        'assets/brand/icon.svg': icon(mark, 0.61),
        'assets/brand/icon-small.svg': small,
        'web/favicon.svg': small,
    }
    page, count = re.subn(
        r'(?<=<div id="start")([^>]*>\s*)<svg.*?</svg>',
        lambda m: m[1] + START.format(width=round((right - left) * scale, 1), height=HEIGHT, paths=''.join(
            f'\n      <path {paint} d="{drawn(p, scale, -left, -top)}"/>'
            for paint, p in (('fill="currentColor"', letters), ('class="tick"', mark)))),
        open('web/index.html', encoding='utf-8').read(), flags=re.S)
    if count != 1:
        raise SystemExit('web/index.html: no start screen with the logo')
    files['web/index.html'] = page
    for name, text in files.items():
        with open(name, 'w', encoding='utf-8') as f:
            f.write(text)


if __name__ == '__main__':
    main()
