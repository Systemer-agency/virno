"""The marks of virno as SVG files of the client, from the master files of the brand book.

The logo is the lowercase word «virno» whose first letter is the check mark: green on a light
ground, light green on ink (docs/brand/logos/virno). Reads its master files and writes

    assets/brand/logo.svg         the word, two paths (the letters, then the check mark), cut to its
                                  outline: the side panel, the login, «Про програму»
    assets/brand/check.svg        the check mark for small sizes: the mark «звірено»
    assets/brand/icon.svg         the white check mark on the green rounded square: the icons of
                                  the program
    assets/brand/icon-small.svg   the same with a heavier mark, for 32 px and less
    web/favicon.svg               the small picture for the browser tab
    web/index.html                the logo of the start screen

Run from engine/app, then tool/brand_outlines.py and tool/brand_icons.js:

    python3 tool/brand_marks.py
"""
import re

MASTER = '../../docs/brand/logos/virno'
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


def main():
    letters, mark = paths('virno-logo')
    boxes = [bounds(letters), bounds(mark)]
    left, top = (min(b[i] for b in boxes) for i in (0, 1))
    right, bottom = (max(b[i] for b in boxes) for i in (2, 3))
    scale = HEIGHT / (bottom - top)
    width = round((right - left) * scale, 1)
    ink = re.findall(r'<path fill="(#\w+)"', open(f'{MASTER}/virno-logo.svg', encoding='utf-8').read())
    logo = svg(width, HEIGHT, ''.join(
        f'<path fill="{fill}" d="{drawn(p, scale, -left, -top)}"/>'
        for fill, p in zip(ink, (letters, mark))))
    copy = lambda name: open(f'{MASTER}/{name}.svg', encoding='utf-8').read().replace(' role="img"', '')
    files = {
        'assets/brand/logo.svg': logo,
        'assets/brand/check.svg': copy('halochka-dribna'),
        'assets/brand/icon.svg': copy('ikonka'),
        'assets/brand/icon-small.svg': copy('favicon'),
        'web/favicon.svg': copy('favicon'),
    }
    page, count = re.subn(
        r'(?<=<div id="start")([^>]*>\s*)<svg.*?</svg>',
        lambda m: m[1] + START.format(width=width, height=HEIGHT, paths=''.join(
            f'\n      <path class="{part}" d="{drawn(p, scale, -left, -top)}"/>'
            for part, p in (('letters', letters), ('check', mark)))),
        open('web/index.html', encoding='utf-8').read(), flags=re.S)
    if count != 1:
        raise SystemExit('web/index.html: no start screen with the logo')
    files['web/index.html'] = page
    for name, text in files.items():
        with open(name, 'w', encoding='utf-8') as f:
            f.write(text)


if __name__ == '__main__':
    main()
