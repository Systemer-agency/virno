import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';

part 'glass_icons.g.dart';

/// The drawing of an icon of the brand book on its field of 64 × 64: a shape in
/// the gradient of its section ([under]), a sheet of glass over it ([glass]),
/// through which the shape shows blurred, and the dark sign on the glass
/// ([signs]).
class GlassIconData {
  GlassIconData(
    this.name, {
    required this.light,
    required this.deep,
    required this._under,
    required this._glass,
    required this._signs,
  });

  /// The name of its file in docs/brand/icons.
  final String name;

  /// The ends of the gradient.
  final Color light;
  final Color deep;

  final List<Path> Function() _under;
  final List<Path> Function() _glass;
  final List<GlassSign> Function() _signs;

  late final List<Path> under = _under();
  late final List<Path> glass = _glass();
  late final List<GlassSign> signs = _signs();

  /// The side of the field the numbers are for.
  static const double field = 64;

  static const double _blur = 3.2;

  /// [colors] across the bounds of [shape], from its top start to ([x], [y]) of
  /// its width and height.
  static ui.Gradient _across(
    Path shape,
    double x,
    double y,
    List<Color> colors, [
    List<double>? stops,
  ]) {
    final b = shape.getBounds();
    return ui.Gradient.linear(
      Offset.zero,
      Offset(x, y),
      colors,
      stops,
      TileMode.clamp,
      Float64List.fromList([
        b.width, 0, 0, 0, //
        0, b.height, 0, 0, //
        0, 0, 1, 0, //
        b.left, b.top, 0, 1, //
      ]),
    );
  }

  late final ui.Picture _picture = _record();

  ui.Picture _record() {
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder);
    Paint body(Path p) => Paint()..shader = _across(p, 0.35, 1, [light, deep]);
    for (final p in under) {
      canvas.drawPath(p, body(p));
    }
    final window = Path();
    for (final p in glass) {
      window.addPath(p, Offset.zero);
    }
    canvas
      ..save()
      ..clipPath(window)
      ..drawPaint(Paint()..color = light.withValues(alpha: 0.28));
    for (final p in under) {
      canvas.drawPath(
        p,
        body(p)
          ..color = Colors.black.withValues(alpha: 0.95)
          ..maskFilter = const MaskFilter.blur(BlurStyle.normal, _blur),
      );
    }
    canvas.restore();
    for (final p in glass) {
      canvas
        ..drawPath(
          p,
          Paint()
            ..shader = _across(p, 0.4, 1, [
              Colors.white.withValues(alpha: 0.74),
              light.withValues(alpha: 0.46),
            ]),
        )
        ..drawPath(
          p,
          Paint()
            ..style = PaintingStyle.stroke
            ..strokeWidth = 1.5
            ..shader = _across(
              p,
              0.6,
              1,
              [
                Colors.white,
                Colors.white.withValues(alpha: 0.25),
                deep.withValues(alpha: 0.5),
              ],
              const [0, 0.55, 1],
            ),
        );
    }
    for (final s in signs) {
      canvas.drawPath(s.path, s.paint);
    }
    return recorder.endRecording();
  }

  /// Draws the icon into the square of [side] at the origin of [canvas].
  void paint(Canvas canvas, double side) {
    canvas
      ..save()
      ..scale(side / field)
      ..drawPicture(_picture)
      ..restore();
  }
}

/// A sign on the glass: a filled outline, or a line of [width].
class GlassSign {
  const GlassSign(this.path, this.color, {this.width});

  final Path path;
  final Color color;
  final double? width;

  Paint get paint => width == null
      ? (Paint()..color = color)
      : (Paint()
          ..color = color
          ..style = PaintingStyle.stroke
          ..strokeWidth = width!
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round);
}

/// An icon of a section or of a document at [size]. It only accompanies a name,
/// so a screen reader passes it by.
class GlassIcon extends StatelessWidget {
  const GlassIcon(
    this.icon, {
    super.key,
    required this.size,
    this.faded = false,
  });

  final GlassIconData icon;
  final double size;

  /// The section is not used: the icon steps back with its name.
  final bool faded;

  @override
  Widget build(BuildContext context) {
    final drawn = ExcludeSemantics(
      child: RepaintBoundary(
        child: CustomPaint(
          size: Size.square(size),
          painter: _GlassPainter(icon),
        ),
      ),
    );
    return faded ? Opacity(opacity: 0.45, child: drawn) : drawn;
  }
}

class _GlassPainter extends CustomPainter {
  const _GlassPainter(this.icon);

  final GlassIconData icon;

  @override
  void paint(Canvas canvas, Size size) => icon.paint(canvas, size.shortestSide);

  @override
  bool shouldRepaint(_GlassPainter old) => !identical(old.icon, icon);
}
