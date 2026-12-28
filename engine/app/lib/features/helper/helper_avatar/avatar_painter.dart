import 'dart:math' as math;
import 'dart:ui' show lerpDouble;

import 'package:flutter/rendering.dart';

import '../../../core/ui/ds/ds.dart';
import 'avatar_face.dart';

/// The drawing of the helper: a colleague with round glasses and a pencil
/// behind the ear, in a cardigan of the ink of the brand.
///
/// Everything is on one grid of 240 units, from the head to the shoulders. A
/// small picture shows the head; a large one the shoulders and the hand too
/// ([bust] from 0 to 1). It is always the same person: only the eyes, the brows,
/// the mouth, the tilt of the head and the marks round it change.
class AvatarPainter extends CustomPainter {
  const AvatarPainter({
    required this.face,
    required this.ring,
    required this.bust,
  });

  final AvatarFace face;

  /// The colour of the ring round the picture.
  final Color ring;

  final double bust;

  /// The size from which the ring stands apart from the picture; on a smaller
  /// one it is its edge.
  static const apart = 40.0;

  static const _head = Rect.fromLTWH(37, 20, 166, 166);
  static const _bust = Rect.fromLTWH(6, 16, 228, 228);

  @override
  void paint(Canvas canvas, Size size) {
    final side = size.shortestSide;
    final center = size.center(Offset.zero);
    final far = side >= apart;
    // The picture makes room for the ring as the ring is drawn.
    final shown = (face.ring / 0.28).clamp(0.0, 1.0);
    final radius = side / 2 * (far ? 1 - 0.1 * shown : 1);
    final view = Rect.lerp(_head, _bust, bust)!;
    canvas
      ..save()
      ..translate(center.dx, center.dy)
      ..scale(radius * 2 / view.width)
      ..translate(-view.center.dx, -view.center.dy)
      ..save()
      ..clipPath(Path()..addOval(view))
      ..drawRect(view, _fill(DsCharacter.ground));
    _paintBody(canvas);
    _paintHead(canvas);
    if (face.arm > 0) _paintHand(canvas);
    canvas.restore();
    _paintMarks(canvas, view);
    canvas.restore();
    if (face.ring > 0) _paintRing(canvas, center, side, far: far);
  }

  void _paintRing(
    Canvas canvas,
    Offset center,
    double side, {
    required bool far,
  }) {
    final width = far ? math.max(2.0, side * 0.03) : 2.0;
    canvas.drawArc(
      Rect.fromCircle(center: center, radius: (side - width) / 2),
      2 * math.pi * (face.turn - 0.25),
      2 * math.pi * face.ring,
      false,
      _line(ring, width)..strokeCap = StrokeCap.butt,
    );
  }

  void _paintBody(Canvas canvas) {
    canvas
      ..save()
      ..translate(0, -1.6 * face.lift)
      ..drawPath(_jacket, _fill(DsCharacter.jacket))
      ..drawPath(_shirt, _fill(DsCharacter.white))
      ..drawPath(_neck, _fill(DsCharacter.skin))
      ..drawPath(_neckShade, _fill(DsCharacter.skinShade));
    for (final collar in [_collarLeft, _collarRight]) {
      canvas
        ..drawPath(collar, _fill(DsCharacter.white))
        ..drawPath(collar, _line(DsCharacter.shirtEdge, 1.6));
    }
    canvas
      ..drawPath(_trimLeft, _fill(DsCharacter.trim))
      ..drawPath(_trimRight, _fill(DsCharacter.trim))
      ..restore();
  }

  void _paintHead(Canvas canvas) {
    canvas
      ..save()
      ..translate(120, 152 - 3 * face.lift)
      ..rotate(face.tilt * math.pi / 180)
      ..translate(-120, -152)
      ..drawPath(_hairBack, _fill(DsCharacter.hair));
    _paintPencil(canvas);
    final cheeks = _fill(DsCharacter.blush.withValues(alpha: face.blush));
    final lens = _fill(DsCharacter.white.withValues(alpha: 0.3));
    for (final side in _sides) {
      canvas.drawOval(_around(120 + 41 * side, 114, 8, 11), _ear);
    }
    canvas.drawPath(_shape, _fill(DsCharacter.skin));
    for (final side in _sides) {
      canvas
        ..drawOval(_around(120 + 26 * side, 129, 7.5, 4.4), cheeks)
        ..drawCircle(Offset(120 + _eyeX * side, _eyeY), _lens, lens);
      _paintEye(canvas, 120 + _eyeX * side);
    }
    canvas.drawPath(_nose, _line(DsCharacter.skinLine, 2.4));
    _paintMouth(canvas);
    final frame = _line(DsCharacter.ink, 3.4);
    for (final side in _sides) {
      canvas.drawCircle(Offset(120 + _eyeX * side, _eyeY), _lens, frame);
    }
    canvas.drawPath(_temples, frame);
    _paintBrow(canvas, -1, face.browLeft);
    _paintBrow(canvas, 1, face.browRight);
    canvas
      ..drawPath(_hairFront, _fill(DsCharacter.hair))
      ..drawPath(_tuft, _fill(DsCharacter.hair))
      ..drawPath(_hairShine, _line(DsCharacter.hairLight, 3))
      ..restore();
  }

  void _paintEye(Canvas canvas, double x) {
    // Open eyes close first, and then laugh as two arcs.
    final open = face.eyes * (1 - 2 * face.joy).clamp(0.0, 1.0);
    if (open >= 0.15) {
      final at = Offset(x + 4.5 * face.lookX, _eyeY + 4.2 * face.lookY);
      canvas
        ..drawOval(_around(at.dx, at.dy, 5.4, 7 * open), _fill(DsCharacter.ink))
        ..drawCircle(
          at.translate(1.7, -2.4 * open),
          1.7,
          _fill(DsCharacter.white),
        );
      return;
    }
    final laugh = (2 * face.joy - 1).clamp(0.0, 1.0);
    canvas.drawPath(
      Path()
        ..moveTo(x - 7, 112 + laugh)
        ..quadraticBezierTo(
          x,
          lerpDouble(116, 103, laugh)!,
          x + 7,
          112 + laugh,
        ),
      _line(DsCharacter.ink, 3.4),
    );
  }

  void _paintBrow(Canvas canvas, double side, double up) {
    final x = 120 + _eyeX * side;
    canvas.drawPath(
      Path()
        ..moveTo(x + 10 * side, 88 - 6 * up + 3 * face.worry)
        ..quadraticBezierTo(
          x,
          83 - 6 * up - face.worry,
          x - 9 * side,
          87 - 6 * up - 4 * face.worry,
        ),
      _line(DsCharacter.hair, 4),
    );
  }

  void _paintMouth(Canvas canvas) {
    const y = 136.0;
    final half = 11 * face.width;
    final low = y + 8 * face.smile + 12 * face.open;
    if (face.open <= 0.05) {
      canvas.drawPath(
        Path()
          ..moveTo(120 - half, y)
          ..quadraticBezierTo(120, y + 9 * face.smile, 120 + half, y),
        _line(DsCharacter.lips, 3),
      );
      return;
    }
    final mouth = Path()
      ..moveTo(120 - half, y)
      ..quadraticBezierTo(120, y + 3 * face.smile, 120 + half, y)
      ..quadraticBezierTo(120, low, 120 - half, y)
      ..close();
    canvas
      ..drawPath(mouth, _fill(DsCharacter.mouth))
      ..drawPath(mouth, _line(DsCharacter.lips, 1.6));
  }

  void _paintPencil(Canvas canvas) {
    canvas
      ..save()
      ..translate(160, 94)
      ..rotate(-32 * math.pi / 180)
      ..drawRect(const Rect.fromLTWH(-6, -4, 36, 8), _fill(DsCharacter.pencil))
      ..drawRect(
        const Rect.fromLTWH(-6, 0, 36, 4),
        _fill(DsCharacter.pencilShade),
      )
      ..drawRect(const Rect.fromLTWH(30, -4, 7, 8), _fill(DsCharacter.trim))
      ..restore();
  }

  void _paintHand(Canvas canvas) {
    canvas
      ..save()
      ..translate(0, 90 * (1 - face.arm))
      ..drawPath(_sleeve, _fill(DsCharacter.jacket))
      ..drawPath(_cuff, _fill(DsCharacter.white))
      ..translate(198, 184)
      ..rotate(face.wave * math.pi / 180)
      ..translate(-198, -184)
      ..drawPath(_palm, _fill(DsCharacter.skin))
      ..drawPath(_fingers, _line(DsCharacter.skin, 6.4))
      ..drawPath(_crease, _line(DsCharacter.skinShade, 1.8))
      ..restore();
  }

  /// The strokes and the rays are on the left, away from the pencil; «!» is on
  /// the right.
  void _paintMarks(Canvas canvas, Rect view) {
    final k = view.width / _head.width;
    Offset at(double angle, double part) =>
        view.center +
        Offset(math.cos(angle), math.sin(angle)) * (view.width / 2 * part);
    Paint stroke(Color color, double width, double seen) =>
        _line(color.withValues(alpha: seen), width * k)
          ..strokeCap = StrokeCap.butt;
    if (face.thinks > 0) {
      // The strokes of a page being written, one after another.
      for (var i = 0; i < 3; i++) {
        final now = (face.step * 3).floor() % 3 == i;
        final mark = at(-2.68 + i * 0.23, 0.87);
        final half = Offset(-3, 7) * k;
        canvas.drawLine(
          mark + half,
          mark - half,
          stroke(DsCharacter.ink, 5, face.thinks * (now ? 1 : 0.35)),
        );
      }
    }
    if (face.cheers > 0) {
      for (final angle in const [-2.76, -2.46, -2.16]) {
        canvas.drawLine(
          at(angle, 0.8),
          at(angle, 0.8 + 0.13 * face.cheers),
          stroke(DsCharacter.trim, 4.5, face.cheers),
        );
      }
    }
    if (face.warns > 0) {
      canvas
        ..save()
        ..translate(at(-0.78, 0.86).dx, at(-0.78, 0.86).dy)
        ..scale(k * face.warns)
        ..drawCircle(Offset.zero, 17, _fill(DsCharacter.warning))
        ..drawCircle(Offset.zero, 17, _line(DsCharacter.onWarning, 2.6))
        ..drawRect(
          const Rect.fromLTWH(-2.3, -10, 4.6, 11.5),
          _fill(DsCharacter.onWarning),
        )
        ..drawCircle(const Offset(0, 7), 2.8, _fill(DsCharacter.onWarning))
        ..restore();
    }
  }

  @override
  bool shouldRepaint(AvatarPainter old) =>
      old.face != face || old.ring != ring || old.bust != bust;

  // ---- the shapes

  static const _sides = [-1.0, 1.0];
  static const _eyeX = 18.0;
  static const _eyeY = 111.0;
  static const _lens = 15.5;

  static Paint get _ear => _fill(DsCharacter.skinShade);

  static Paint _fill(Color color) => Paint()..color = color;

  static Paint _line(Color color, double width) => Paint()
    ..color = color
    ..style = PaintingStyle.stroke
    ..strokeWidth = width
    ..strokeCap = StrokeCap.round
    ..strokeJoin = StrokeJoin.round;

  static Rect _around(
    double x,
    double y,
    double halfWidth,
    double halfHeight,
  ) => Rect.fromCenter(
    center: Offset(x, y),
    width: 2 * halfWidth,
    height: 2 * halfHeight,
  );

  static final _jacket = _path(
    'M16 262 C18 206 44 190 88 180 L104 174 L136 174 L152 180 '
    'C196 190 222 206 224 262 Z',
  );
  static final _shirt = _path(
    'M100 172 L140 172 L150 180 L132 262 L108 262 L90 180 Z',
  );
  static final _neck = _path(
    'M104 138 L104 174 C110 192 130 192 136 174 L136 138 Z',
  );
  static final _neckShade = _path(
    'M104 148 C112 162 128 162 136 148 L136 138 L104 138 Z',
  );
  static final _collarLeft = _path('M104 172 L120 194 L106 206 L93 180 Z');
  static final _collarRight = _path('M136 172 L120 194 L134 206 L147 180 Z');
  static final _trimLeft = _path('M88 180 L93 179 L119 262 L107 262 Z');
  static final _trimRight = _path('M152 180 L147 179 L121 262 L133 262 Z');

  static final _shape = _path(
    'M80 100 C80 70 98 58 120 58 C142 58 160 70 160 100 '
    'C160 130 146 153 120 155 C94 153 80 130 80 100 Z',
  );
  static final _nose = _path('M120 116 Q117 123 121 125');
  static final _temples = _path(
    'M117.5 109 Q120 106.5 122.5 109 M86.5 109 L79 106 M153.5 109 L161 106',
  );

  static final _hairBack = _path(
    'M74 112 C66 66 88 36 124 36 C158 36 176 66 166 112 L160 118 L80 118 Z',
  );
  static final _hairFront = _path(
    'M76 108 C68 70 86 40 122 38 C158 36 172 66 164 108 '
    'C160 94 156 84 148 76 C140 80 128 80 118 74 '
    'C112 82 98 86 88 84 C82 90 78 98 76 108 Z',
  );
  static final _tuft = _path(
    'M116 40 C118 28 132 24 140 30 C134 32 132 36 132 42 Z',
  );
  static final _hairShine = _path(
    'M118 74 C126 66 130 56 128 46 M96 50 C104 44 116 42 124 44',
  );

  static final _sleeve = _path(
    'M168 262 C168 214 176 196 186 180 L208 190 C204 206 202 224 204 262 Z',
  );
  static final _cuff = _path('M185 181 L208 191 L205 198 L182 188 Z');
  static final _palm = _path(
    'M187 172 C184 160 189 150 199 149 C209 149 215 157 212 169 '
    'C210 180 204 185 197 184 C191 183 188 178 187 172 Z',
  );
  static final _fingers = _path(
    'M192 155 L188 139 M198.5 152 L198 134 M205 153 L208 136 '
    'M210 159 L217 146 M189 172 L179 162',
  );
  static final _crease = _path('M195 171 Q201 174 207 169');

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
