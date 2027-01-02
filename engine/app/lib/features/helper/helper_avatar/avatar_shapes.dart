import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

import '../../../core/ui/ds/ds.dart';

/// The shapes of the character and the light on them, on the grid of 240 units
/// that `AvatarPainter` draws on. The light falls from above on the left.
abstract final class AvatarShapes {
  // ---- the body

  static final jacket = _path(
    'M6 262 C8 210 32 192 82 180 L100 173 L140 173 L158 180 '
    'C208 192 232 210 234 262 Z',
  );
  static final jacketFolds = _path(
    'M52 262 C54 238 52 226 46 216 M188 262 C186 238 188 226 194 216',
  );
  static final shirt = _path(
    'M96 171 L144 171 L156 181 L132 262 L108 262 L84 181 Z',
  );
  static final neck = _path(
    'M98 138 L98 173 C104 193 136 193 142 173 L142 138 Z',
  );
  static final neckShade = _path(
    'M98 146 L142 146 L142 167 C134 178 106 178 98 167 Z',
  );
  static final collarLeft = _path(
    'M98 167 L120 195 L105 213 C97 203 91 193 86 181 C90 176 94 171 98 167 Z',
  );
  static final collarRight = _path(
    'M142 167 L120 195 L135 213 C143 203 149 193 154 181 C150 176 146 171 142 167 Z',
  );
  static final placket = _path('M120 197 L120 262');
  static final trimLeft = _path(
    'M80 181.5 L88 179 L119 252 L119 262 L106 262 Z',
  );
  static final trimRight = _path(
    'M160 181.5 L152 179 L121 252 L121 262 L134 262 Z',
  );

  // ---- the head

  static final face = _path(
    'M74 100 C74 66 94 50 120 50 C146 50 166 66 166 100 '
    'C166 120 163 134 153 146 C145 156 133 164 120 164 '
    'C107 164 95 156 87 146 C77 134 74 120 74 100 Z',
  );
  static final nose = _path('M116 125 Q120.5 130 125 125');
  static final earFold = _path(
    'M68 109 C64 111 65 119 69 121 M172 109 C176 111 175 119 171 121',
  );
  static final temples = _path(
    'M116.8 110 Q120 107 123.2 110 M80 108 L71 104 M160 108 L169 104',
  );

  static final hairBack = _path(
    'M71 116 C60 72 78 34 120 34 C162 34 180 72 169 116 Z',
  );
  static final hairFront = _path(
    'M70 113 C60 90 58 66 68 50 C73 37 85 28 98 27 '
    'C104 17 122 12 136 17 C133 19 131 21 131 23 '
    'C147 22 160 30 165 42 C178 55 181 86 170 113 '
    'C169 98 165 86 156 78 C151 73 148 66 147 58 '
    'C139 69 126 75 110 77 C114 74 117 71 119 67 '
    'C108 75 96 79 86 80 C78 87 73 99 70 113 Z',
  );
  static final hairLocks = _path(
    'M147 58 C149 47 143 37 132 32 M119 67 C128 60 132 51 130 42 '
    'M82 76 C75 66 75 54 82 45 M161 76 C167 67 168 57 163 49',
  );
  static final hairShine = _path(
    'M88 50 C93 38 107 32 122 35 C109 37 99 43 95 54 C93 58 86 56 88 50 Z',
  );

  // ---- the hand, upright, with the wrist at (0, 0): it turns round that point,
  // and the sleeve and the cuff are on the same axis

  /// Where the wrist is in the picture, and how far the whole arm leans.
  static const wrist = Offset(189, 191);
  static const lean = 5.0;

  static final sleeve = _path(
    'M-16.5 9 L16.5 9 C19 28 24 48 29 80 L-27 80 C-23 50 -19 28 -16.5 9 Z',
  );
  static final sleeveEdges = _path(
    'M-16.5 9 C-19 28 -23 50 -27 80 M16.5 9 C19 28 24 48 29 80',
  );
  static final cuff = _path(
    'M-11.5 1.5 L11.5 1.5 Q15.5 1.5 15.5 5.5 L15.5 9.5 Q15.5 13.5 11.5 13.5 '
    'L-11.5 13.5 Q-15.5 13.5 -15.5 9.5 L-15.5 5.5 Q-15.5 1.5 -11.5 1.5 Z',
  );
  static final palm = _path(
    'M-10 9 L-10.5 -4 C-13 -12 -16.4 -20 -16.4 -30 C-16.4 -38 -9 -41 0 -41 '
    'C9 -41 16.2 -38 16.3 -30 C16.4 -19 12.5 -11 10.5 -4 L10 9 Z',
  );
  static final fingers = _path(
    'M-12 -35 L-15.5 -57 M-3.9 -38 L-4.8 -63 M4.6 -38 L6.4 -60.5',
  );
  static final littleFinger = _path('M12.3 -33 L17.6 -50');
  static final thumb = _path('M-10 -13 C-17 -18 -22 -25 -25.5 -33');
  static final palmLines = _path(
    'M-8 -40 L-8.7 -46.5 M0.4 -41 L0.6 -47.5 M8.5 -39 L9.7 -45 '
    'M-9.5 -27 C-4.5 -23.5 -3.5 -15 -6.5 -8 M-1 -24 Q6 -22.5 10.5 -27',
  );
  static final wristShade = _path('M-10.4 -2 L10.4 -2 L10 5 L-10 5 Z');

  // ---- the light

  /// On the disc behind the character, which has the colours of a section.
  static ui.Gradient onGround(DsSection section) => _onGround[section] ??=
      _radial(const Offset(88, 78), 170, [section.tint, section.band]);
  static final _onGround = <DsSection, ui.Gradient>{};
  static final onJacket = _radial(const Offset(70, 182), 130, const [
    DsCharacter.jacketLight,
    DsCharacter.jacket,
  ]);
  static final onSleeve = ui.Gradient.linear(
    const Offset(-22, 0),
    const Offset(26, 0),
    const [DsCharacter.sleeveLight, DsCharacter.sleeve],
  );
  static final onFace = ui.Gradient.radial(
    const Offset(104, 88),
    88,
    const [DsCharacter.skinLight, DsCharacter.skin, DsCharacter.skinShade],
    const [0, 0.62, 1],
  );
  static final onHair = _radial(const Offset(98, 34), 84, const [
    DsCharacter.hairLight,
    DsCharacter.hair,
  ]);

  static ui.Gradient _radial(
    Offset center,
    double radius,
    List<Color> colors,
  ) => ui.Gradient.radial(center, radius, colors);

  /// A path written as in SVG, with the commands M, L, Q, C and Z and absolute
  /// coordinates.
  static Path _path(String d) {
    final path = Path();
    for (final m in RegExp('([MLQCZ])([^MLQCZ]*)').allMatches(d)) {
      final n = [
        for (final x in RegExp(r'-?[\d.]+').allMatches(m[2]!))
          double.parse(x[0]!),
      ];
      switch (m[1]) {
        case 'M':
          path.moveTo(n[0], n[1]);
        case 'L':
          path.lineTo(n[0], n[1]);
        case 'Q':
          path.quadraticBezierTo(n[0], n[1], n[2], n[3]);
        case 'C':
          path.cubicTo(n[0], n[1], n[2], n[3], n[4], n[5]);
        case _:
          path.close();
      }
    }
    return path;
  }
}
