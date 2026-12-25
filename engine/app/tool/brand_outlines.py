"""The outlines of the logo of virno for the client.

Reads the two paths (the letters, the check mark) and the view box of assets/brand/logo.svg and the
path of assets/brand/check.svg (made by tool/brand_marks.py) and writes lib/core/ui/ds/brand/brand_outlines.dart: the paths in absolute
coordinates, exact in decimals, one segment on a line. Run from engine/app after the logo changes,
then `dart format lib`:

    python3 tool/brand_outlines.py lib/core/ui/ds/brand/brand_outlines.dart

test/core/ui/ds/brand/brand_outlines_test.dart reads the SVG files and compares.
"""
import re, sys
from decimal import Decimal as D
from brand_marks import bounds, segments
def paths(fn):
    s=open(fn).read()
    return [m[1] for m in re.finditer(r'<path [^>]*d="([^"]*)"',s)]
def absolute(d):
    toks=re.findall(r'[MmLlHhVvCcZz]|-?(?:\d+\.?\d*|\.\d+)',d)
    out=[]; i=0; x=y=sx=sy=D(0); cmd=None
    def num():
        nonlocal i; v=D(toks[i]); i+=1; return v
    while i<len(toks):
        if re.match(r'[A-Za-z]',toks[i]): cmd=toks[i]; i+=1
        rel=cmd.islower(); ox,oy=(x,y) if rel else (D(0),D(0)); c=cmd.upper()
        if c=='M':
            x=ox+num(); y=oy+num(); out.append(('M',[x,y])); sx,sy=x,y; cmd='l' if rel else 'L'
        elif c=='L':
            x=ox+num(); y=oy+num(); out.append(('L',[x,y]))
        elif c=='H':
            x=ox+num(); out.append(('L',[x,y]))
        elif c=='V':
            y=oy+num(); out.append(('L',[x,y]))
        elif c=='C':
            a=[ox+num(),oy+num(),ox+num(),oy+num()]; x=ox+num(); y=oy+num(); out.append(('C',a+[x,y]))
        elif c=='Z':
            out.append(('Z',[])); x,y=sx,sy
    # drop the empty «m0 0» after a «z»: a move to the start of the closed contour, nothing drawn
    clean=[]
    for k,(c,a) in enumerate(out):
        nxt=out[k+1][0] if k+1<len(out) else None
        if c=='M' and (nxt in (None,'M','Z')): continue
        clean.append((c,a))
    return clean
code={'M':0,'L':1,'C':2,'Z':3}
def dart(segs):
    lines=[]
    for c,a in segs:
        nums=[str(code[c])]+[format(v.normalize(),'f') if v!=0 else '0' for v in a]
        lines.append('    '+', '.join(nums)+',')
    return '\n'.join(lines)
letters,tick=(absolute(p) for p in paths('assets/brand/logo.svg'))
small,=(absolute(p) for p in paths('assets/brand/check.svg'))
smallWidth,smallHeight=re.search(r'viewBox="0 0 ([\d.]+) ([\d.]+)"',open('assets/brand/check.svg').read()).groups()
# the box of the drawn check mark, not of the handles of its curves (what `Path.getBounds` gives)
box=', '.join(f'{round(v,1)+0:g}' for v in bounds(segments(paths('assets/brand/logo.svg')[1])))
width,height=re.search(r'viewBox="0 0 ([\d.]+) ([\d.]+)"',open('assets/brand/logo.svg').read()).groups()
open(sys.argv[1],'w').write(f"""import 'package:material_ui/material_ui.dart';

/// The logo of virno as vector outlines, from `assets/brand/logo.svg`: the
/// lowercase word «virno» whose first letter is the check mark. The check mark
/// is an outline of its own, because it has a colour of its own, and it appears
/// after the letters. [small] is the check mark for small sizes
/// (`assets/brand/check.svg`), a little heavier: the mark «звірено» of a grid,
/// a step, a month.
/// `tool/brand_marks.py` makes the files from the master of the brand book
/// (`docs/brand/logos/virno`); the outlines here are their paths in absolute
/// coordinates (`brand_outlines_test.dart` reads the files and compares).
/// `BrandLogo`, `BrandWordmark` and `CheckMark` paint them at any size: there
/// is no image to load, the logo appears in the first frame, and no number is
/// parsed at run time. `tool/brand_outlines.py` generates this file: change the
/// SVG file, not these numbers.
///
/// An outline is a flat list of segments: [move] x y, [line] x y, [cubic] x1 y1
/// x2 y2 x y, [close].
abstract final class BrandOutlines {{
  /// Outline segment codes.
  static const move = 0.0;
  static const line = 1.0;
  static const cubic = 2.0;
  static const close = 3.0;

  /// The view box of the logo.
  static const logoSize = Size({width}, {height});

  /// The box of the check mark in it.
  static const tickBox = Rect.fromLTRB({box});

  /// The view box of the check mark for small sizes.
  static const smallSize = Size({smallWidth}, {smallHeight});

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the logo after the check mark (the first path of
  /// `logo.svg`).
  static const letters = <double>[
{dart(letters)}
  ];

  /// The check mark, the «v» of the logo (the second path of `logo.svg`).
  static const tick = <double>[
{dart(tick)}
  ];

  /// The check mark for small sizes (`check.svg`).
  static const small = <double>[
{dart(small)}
  ];
  // dart format on

  /// [outline] as a [Path].
  static Path pathOf(List<double> outline) {{
    final path = Path();
    var i = 0;
    while (i < outline.length) {{
      final code = outline[i];
      final at = i + 1;
      if (code == move) {{
        path.moveTo(outline[at], outline[at + 1]);
        i = at + 2;
      }} else if (code == line) {{
        path.lineTo(outline[at], outline[at + 1]);
        i = at + 2;
      }} else if (code == cubic) {{
        path.cubicTo(
          outline[at],
          outline[at + 1],
          outline[at + 2],
          outline[at + 3],
          outline[at + 4],
          outline[at + 5],
        );
        i = at + 6;
      }} else {{
        path.close();
        i = at;
      }}
    }}
    return path;
  }}
}}
""")
