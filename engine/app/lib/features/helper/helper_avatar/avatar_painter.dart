import 'dart:math' as math;
import 'dart:ui' show lerpDouble;

import 'package:flutter/rendering.dart';

import '../../../core/ui/ds/ds.dart';
import 'avatar_face.dart';
import 'avatar_shapes.dart';

/// What the dot beside the picture says.
enum AvatarSign {
  /// It works on an answer.
  busy(DsCharacter.busy),

  /// It has something to say.
  news(DsCharacter.news),

  /// There is no connection.
  offline(DsCharacter.offline);

  const AvatarSign(this.color);

  final Color color;
}

/// The drawing of the helper: a colleague with round glasses, in a cardigan of
/// the ink of the brand.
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
    required this.section,
    this.sign,
    this.disc = true,
  });

  final AvatarFace face;

  /// The colour of the ring round the picture.
  final Color ring;

  final double bust;

  /// The colours of the disc behind it and of the edges of its cardigan.
  final DsSection section;

  /// What it is busy with, as a dot at the bottom right; `null` for none.
  final AvatarSign? sign;

  /// Whether the picture is a disc with a ring; without it the shoulders end at
  /// the edge of the picture.
  final bool disc;

  /// The size from which the ring stands apart from the picture; on a smaller
  /// one it is its edge.
  static const apart = 40.0;

  static const _head = Rect.fromLTWH(37, 11, 166, 166);
  static const _bust = Rect.fromLTWH(8, 9, 224, 224);

  @override
  void paint(Canvas canvas, Size size) {
    final side = size.shortestSide;
    final center = size.center(Offset.zero);
    final far = side >= apart;
    // The picture makes room for the ring as the ring is drawn.
    final shown = disc ? (face.ring / 0.28).clamp(0.0, 1.0) : 0.0;
    final radius = side / 2 * (far ? 1 - 0.1 * shown : 1);
    final view = Rect.lerp(_head, _bust, bust)!;
    if (face.fades > 0) {
      canvas.saveLayer(null, Paint()..colorFilter = _faded(face.fades));
    }
    canvas
      ..save()
      ..translate(center.dx, center.dy)
      ..scale(radius * 2 / view.width)
      ..translate(-view.center.dx, -view.center.dy)
      ..save();
    if (disc) {
      canvas
        ..clipPath(Path()..addOval(view))
        ..drawRect(view, _lit(AvatarShapes.onGround(section)));
    } else {
      canvas.clipRect(view);
    }
    _paintBody(canvas);
    _paintHead(canvas);
    if (face.arm > 0) _paintHand(canvas);
    canvas.restore();
    _paintMarks(canvas, view, far: far);
    canvas.restore();
    if (face.fades > 0) canvas.restore();
    if (disc && face.ring > 0) _paintRing(canvas, center, side, far: far);
    if (sign case final sign?) _paintSign(canvas, center, side, sign);
  }

  /// The colours of the picture with [part] of them gone to grey.
  static ColorFilter _faded(double part) {
    const red = 0.2126, green = 0.7152, blue = 0.0722;
    final kept = 1 - 0.85 * part;
    double mix(double of, {required bool own}) =>
        of * (1 - kept) + (own ? kept : 0);
    return ColorFilter.matrix([
      for (final row in const [0, 1, 2]) ...[
        mix(red, own: row == 0),
        mix(green, own: row == 1),
        mix(blue, own: row == 2),
        0,
        0,
      ],
      ...[0, 0, 0, 1, 0],
    ]);
  }

  void _paintSign(Canvas canvas, Offset center, double side, AvatarSign sign) {
    final radius = math.max(4.0, side * 0.12);
    final at = center + Offset(1, 1) * (side / 2 - radius);
    canvas
      ..drawCircle(at, radius, _fill(DsCharacter.white))
      ..drawCircle(at, radius * 0.72, _fill(sign.color));
  }

  void _paintRing(
    Canvas canvas,
    Offset center,
    double side, {
    required bool far,
  }) {
    final width = far ? math.max(2.0, side * 0.025) : 2.0;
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
      ..drawPath(AvatarShapes.jacket, _lit(AvatarShapes.onJacket))
      ..drawPath(
        AvatarShapes.jacketFolds,
        _line(DsCharacter.ink.withValues(alpha: 0.45), 2.4),
      )
      ..drawPath(AvatarShapes.shirt, _fill(DsCharacter.white))
      ..drawPath(AvatarShapes.neck, _fill(DsCharacter.skin))
      ..drawPath(AvatarShapes.neckShade, _fill(DsCharacter.skinShade))
      ..drawPath(AvatarShapes.placket, _line(DsCharacter.shirtShade, 1.6));
    for (final collar in [AvatarShapes.collarLeft, AvatarShapes.collarRight]) {
      canvas
        ..drawPath(collar, _fill(DsCharacter.white))
        ..drawPath(collar, _line(DsCharacter.shirtShade, 1.4));
    }
    canvas
      ..drawPath(AvatarShapes.trimLeft, _fill(section.band))
      ..drawPath(AvatarShapes.trimRight, _fill(section.band))
      ..restore();
  }

  void _paintHead(Canvas canvas) {
    canvas
      ..save()
      ..translate(120, 156 - 3 * face.lift)
      ..rotate(face.tilt * math.pi / 180)
      ..translate(-120, -156)
      ..drawPath(AvatarShapes.hairBack, _fill(DsCharacter.hair));
    for (final side in _sides) {
      canvas.drawOval(
        _around(120 + 48 * side, 115, 9.5, 12.5),
        _fill(side < 0 ? DsCharacter.skin : DsCharacter.skinShade),
      );
    }
    canvas
      ..drawPath(AvatarShapes.earFold, _line(DsCharacter.skinLine, 2))
      ..drawPath(AvatarShapes.face, _lit(AvatarShapes.onFace))
      // The hair throws a shadow on the forehead.
      ..save()
      ..clipPath(AvatarShapes.face)
      ..translate(1.5, 5)
      ..drawPath(
        AvatarShapes.hairFront,
        _fill(DsCharacter.skinShade.withValues(alpha: 0.75)),
      )
      ..translate(-1.5, -5);
    final blush = _fill(DsCharacter.blush.withValues(alpha: 0.75 * face.blush));
    for (final side in _sides) {
      canvas.drawOval(_around(120 + 32 * side, 138, 11, 6.5), blush);
    }
    canvas.restore();
    for (final side in _sides) {
      final x = 120 + _eyeX * side;
      canvas.drawCircle(
        Offset(x, _eyeY),
        _lens,
        _fill(DsCharacter.white.withValues(alpha: 0.28)),
      );
      _paintEye(canvas, x);
    }
    canvas.drawPath(AvatarShapes.nose, _line(DsCharacter.skinLine, 2.8));
    _paintMouth(canvas);
    _paintBrow(canvas, -1, face.browLeft);
    _paintBrow(canvas, 1, face.browRight);
    canvas
      ..drawPath(AvatarShapes.hairFront, _lit(AvatarShapes.onHair))
      ..drawPath(
        AvatarShapes.hairLocks,
        _line(DsCharacter.ink.withValues(alpha: 0.35), 2.2),
      )
      ..drawPath(
        AvatarShapes.hairShine,
        _fill(DsCharacter.hairShine.withValues(alpha: 0.7)),
      );
    _paintGlasses(canvas);
    canvas.restore();
  }

  void _paintGlasses(Canvas canvas) {
    final frame = _line(DsCharacter.ink, 3.6);
    final glare = _line(DsCharacter.white.withValues(alpha: 0.75), 2.4);
    for (final side in _sides) {
      final lens = Rect.fromCircle(
        center: Offset(120 + _eyeX * side, _eyeY),
        radius: _lens,
      );
      canvas
        ..drawOval(lens, frame)
        ..drawArc(lens.deflate(4.4), -2.75, 0.6, false, glare);
    }
    canvas.drawPath(AvatarShapes.temples, frame);
  }

  void _paintEye(Canvas canvas, double x) {
    // Open eyes close first, and then laugh as two arcs.
    final open = face.eyes * (1 - 2 * face.joy).clamp(0.0, 1.0);
    if (open >= 0.15) {
      final white = _around(x, _eyeY + 1, 10.4, 10.6 * open);
      final at = Offset(x + 4 * face.lookX, _eyeY + 1 + 4 * face.lookY);
      canvas
        ..save()
        ..clipPath(Path()..addOval(white))
        ..drawRect(white, _fill(DsCharacter.white))
        ..drawCircle(at, 7.6, _fill(DsCharacter.iris))
        ..drawCircle(at, 4.8, _fill(DsCharacter.ink))
        // The lid throws a shadow on the eye.
        ..drawOval(
          white.translate(0, -white.height * 0.84),
          _fill(DsCharacter.eyeShade),
        )
        ..drawCircle(at.translate(2.6, -2.7), 2.3, _fill(DsCharacter.white))
        ..drawCircle(
          at.translate(-3, 3.4),
          1.3,
          _fill(DsCharacter.white.withValues(alpha: 0.8)),
        )
        ..restore()
        ..drawArc(
          white,
          -math.pi + 0.3,
          math.pi - 0.6,
          false,
          _line(DsCharacter.ink, 3),
        );
      return;
    }
    final laugh = (2 * face.joy - 1).clamp(0.0, 1.0);
    canvas.drawPath(
      Path()
        ..moveTo(x - 9.5, 113 + 2 * laugh)
        ..quadraticBezierTo(
          x,
          lerpDouble(119, 101, laugh)!,
          x + 9.5,
          113 + 2 * laugh,
        ),
      _line(DsCharacter.ink, 3.8),
    );
  }

  void _paintBrow(Canvas canvas, double side, double up) {
    final x = 120 + _eyeX * side;
    canvas.drawPath(
      Path()
        ..moveTo(x + 12 * side, 89 - 5 * up + 3 * face.worry)
        ..quadraticBezierTo(
          x + 2 * side,
          83 - 5 * up - face.worry,
          x - 9 * side,
          87 - 5 * up - 4 * face.worry,
        ),
      _line(DsCharacter.hair, 5),
    );
  }

  void _paintMouth(Canvas canvas) {
    const y = 142.0;
    final half = 12.5 * face.width;
    // The corners of a smile go up, and those of a sad mouth down.
    final corner = y - 1.5 * face.smile;
    if (face.open <= 0.05) {
      canvas.drawPath(
        Path()
          ..moveTo(120 - half, corner)
          ..quadraticBezierTo(120, y + 9 * face.smile, 120 + half, corner),
        _line(DsCharacter.lips, 3.4),
      );
      return;
    }
    final low = y + 9 * face.smile + 15 * face.open;
    final mouth = Path()
      ..moveTo(120 - half, corner)
      ..quadraticBezierTo(120, y + 3 * face.smile, 120 + half, corner)
      ..cubicTo(
        120 + half * 0.75,
        low,
        120 - half * 0.75,
        low,
        120 - half,
        corner,
      )
      ..close();
    canvas
      ..drawPath(mouth, _fill(DsCharacter.mouth))
      ..save()
      ..clipPath(mouth)
      ..drawOval(
        _around(120, y + 0.7 * (low - y) + 1.5, half * 0.6, 5),
        _fill(DsCharacter.tongue),
      )
      ..drawRect(
        Rect.fromLTRB(120 - half, y - 4, 120 + half, y + 2 + 2 * face.smile),
        _fill(DsCharacter.white),
      )
      ..restore()
      ..drawPath(mouth, _line(DsCharacter.lips, 2));
  }

  void _paintHand(Canvas canvas) {
    // Beside the head alone there is no room for a hand.
    final down = 110 * (1 - face.arm) + 70 * (1 - (2.5 * bust).clamp(0, 1));
    canvas
      ..save()
      ..translate(AvatarShapes.wrist.dx, AvatarShapes.wrist.dy + down)
      ..rotate(AvatarShapes.lean * math.pi / 180)
      ..drawPath(AvatarShapes.sleeve, _lit(AvatarShapes.onSleeve))
      ..drawPath(
        AvatarShapes.sleeveEdges,
        _line(DsCharacter.ink.withValues(alpha: 0.55), 2.2),
      )
      ..save()
      ..rotate(face.wave * math.pi / 180)
      ..drawPath(AvatarShapes.fingers, _line(DsCharacter.skin, 8.8))
      ..drawPath(AvatarShapes.littleFinger, _line(DsCharacter.skin, 8))
      ..drawPath(AvatarShapes.thumb, _line(DsCharacter.skin, 9.4))
      ..drawPath(AvatarShapes.palm, _fill(DsCharacter.skin))
      ..drawPath(AvatarShapes.palmLines, _line(DsCharacter.skinShade, 1.7))
      ..drawPath(
        AvatarShapes.wristShade,
        _fill(DsCharacter.skinShade.withValues(alpha: 0.55)),
      )
      ..restore()
      ..drawRRect(AvatarShapes.cuff, _fill(DsCharacter.white))
      ..drawRRect(AvatarShapes.cuff, _line(DsCharacter.shirtShade, 1.4))
      ..restore();
  }

  /// The marks are on the left, away from the dot of the sign. A small picture
  /// has room for «!», «?» and the lamp alone: the ring says the rest.
  void _paintMarks(Canvas canvas, Rect view, {required bool far}) {
    final k = view.width / _head.width;
    Offset at(double angle, double part) =>
        view.center +
        Offset(math.cos(angle), math.sin(angle)) * (view.width / 2 * part);
    if (far && face.thinks > 0) {
      // A thought: three dots, one after another.
      final cloud = at(-2.36, 0.8);
      final white = _fill(DsCharacter.white.withValues(alpha: face.thinks));
      canvas
        ..save()
        ..translate(cloud.dx, cloud.dy)
        ..scale(k * (0.6 + 0.4 * face.thinks))
        ..drawLine(
          const Offset(-10.5, 0),
          const Offset(10.5, 0),
          _line(DsCharacter.white.withValues(alpha: face.thinks), 25),
        )
        ..drawCircle(const Offset(15, 15), 4, white);
      for (var i = 0; i < 3; i++) {
        final now = (face.step * 3).floor() % 3 == i;
        canvas.drawCircle(
          Offset(12.0 * (i - 1), 0),
          now ? 4.4 : 3.4,
          _fill(
            DsCharacter.ink.withValues(alpha: face.thinks * (now ? 1 : 0.35)),
          ),
        );
      }
      canvas.restore();
    }
    if (far && face.cheers > 0) {
      // Where the head fills the picture they are lower, beside the hair.
      final lower = -0.42 * (1 - bust);
      for (final angle in const [-2.8, -2.48, -2.16]) {
        canvas.drawLine(
          at(angle + lower, 0.84),
          at(angle + lower, 0.84 + 0.1 * face.cheers),
          _line(DsCharacter.ink.withValues(alpha: face.cheers), 4.6 * k),
        );
      }
    }
    if (face.shines > 0) {
      final lamp = at(-2.36, 0.8);
      canvas
        ..save()
        ..translate(lamp.dx, lamp.dy)
        ..scale(k * face.shines)
        ..drawCircle(Offset.zero, 13, _fill(DsCharacter.lamp))
        ..drawLine(
          const Offset(-5, 16),
          const Offset(5, 16),
          _line(DsCharacter.lampShade, 4.4),
        );
      for (final angle in const [-3.14, -2.36, -1.57, -0.79, 0.0]) {
        final way = Offset(math.cos(angle), math.sin(angle));
        canvas.drawLine(way * 18, way * 23, _line(DsCharacter.lampShade, 3.6));
      }
      canvas.restore();
    }
    if (face.asks > 0) {
      final badge = at(-2.36, 0.82);
      canvas
        ..save()
        ..translate(badge.dx, badge.dy)
        ..scale(k * face.asks)
        ..drawCircle(Offset.zero, 17, _fill(DsCharacter.white))
        ..drawPath(
          Path()
            ..moveTo(-5, -4)
            ..cubicTo(-5, -11, 6, -11, 5.5, -4.5)
            ..cubicTo(5, -0.5, 0, -1, 0, 3.5),
          _line(DsCharacter.ink, 4),
        )
        ..drawCircle(const Offset(0, 9.5), 2.5, _fill(DsCharacter.ink))
        ..restore();
    }
    if (face.warns > 0) {
      final badge = at(-2.36, 0.82);
      canvas
        ..save()
        ..translate(badge.dx, badge.dy)
        ..scale(k * face.warns)
        ..drawCircle(Offset.zero, 17, _fill(DsCharacter.lamp))
        ..drawLine(
          const Offset(0, -8),
          const Offset(0, 0.5),
          _line(DsCharacter.ink, 4.6),
        )
        ..drawCircle(const Offset(0, 8), 2.8, _fill(DsCharacter.ink))
        ..restore();
    }
  }

  @override
  bool shouldRepaint(AvatarPainter old) =>
      old.face != face ||
      old.ring != ring ||
      old.bust != bust ||
      old.section != section ||
      old.disc != disc ||
      old.sign != sign;

  // ---- the shapes

  static const _sides = [-1.0, 1.0];
  static const _eyeX = 21.0;
  static const _eyeY = 112.0;
  static const _lens = 17.6;

  static Paint _fill(Color color) => Paint()..color = color;

  static Paint _lit(Shader light) => Paint()..shader = light;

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
}
