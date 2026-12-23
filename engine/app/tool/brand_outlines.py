"""The outlines of the logo of chekchek for the client.

Reads the paths of assets/brand/logo.svg and logo-h.svg (the copies of the
marks of the site, made from the vectors of the presentation) and writes
lib/core/ui/ds/brand/brand_outlines.dart: each path in absolute coordinates, exact in decimals, one
segment on a line. Run from engine/app after the logo changes, then `dart format lib`:

    python3 tool/brand_outlines.py lib/core/ui/ds/brand/brand_outlines.dart

test/core/ui/ds/brand/brand_outlines_test.dart reads the SVG files and compares.
"""
import re, sys
from decimal import Decimal as D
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
logo=absolute(paths('assets/brand/logo.svg')[0])
logo_h=absolute(paths('assets/brand/logo-h.svg')[0])
open(sys.argv[1],'w').write(f"""import 'package:material_ui/material_ui.dart';

/// The logo of chekchek as vector outlines, from the SVG files of the
/// identity: `assets/brand/logo.svg` — the
/// vertical «chek / chek», the mark of the program; `logo-h.svg` — the
/// same word in one line, the name of the theme «chek chek» in the list of
/// themes (the «k» of the favicon is for the small icons of the web client
/// only). The files are the copies of the marks of the site, made from the
/// vectors of the presentation;
/// the outlines here are their paths in absolute coordinates, a letter is
/// never drawn by hand (`brand_outlines_test.dart` reads the files and
/// compares). Painted by `BrandLogo` and `BrandWordmark` at any size: no
/// image to load, the logo is there in the first frame, and no number is
/// parsed at run time. Written by `tool/brand_outlines.py`: change the SVG
/// files, not these numbers.
///
/// An outline is a flat list of segments: [move] x y, [line] x y,
/// [cubic] x1 y1 x2 y2 x y, [close].
abstract final class BrandOutlines {{
  /// The codes of the segments of an outline.
  static const move = 0.0;
  static const line = 1.0;
  static const cubic = 2.0;
  static const close = 3.0;

  /// The view box of the vertical logo.
  static const logoSize = Size(437.1, 300);

  /// The view box of the logo in one line.
  static const logoLineSize = Size(970.7, 151.5);

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the vertical logo (`logo.svg`).
  static const logo = <double>[
{dart(logo)}
  ];

  /// The letters of the logo in one line (`logo-h.svg`).
  static const logoLine = <double>[
{dart(logo_h)}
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
