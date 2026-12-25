/// Marks on a screenshot (an arrow, an oval, a rectangle), stored in pixels of
/// the picture, painted on screen over the picture and burned into the PNG that
/// is sent (engine/docs/help/01-platform.md, «Повідомлення про проблему»).
library;

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../icons/ds_icons.dart';
import 'markup_style.dart';

/// What a drag draws.
enum MarkTool {
  arrow('Стрілка', '1', DsIcons.outgoing),
  oval('Овал', '2', DsIcons.circle),
  rect('Прямокутник', '3', DsIcons.square);

  const MarkTool(this.label, this.key, this.icon);

  final String label;

  /// The key that chooses the tool (a digit: the same in every layout).
  final String key;
  final IconData icon;
}

/// One mark: a [tool] drawn from [from] to [to], in pixels of the picture (the
/// arrow points at [to]; the oval and the rectangle fill the box spanned by the
/// two corners).
@immutable
class ScreenshotMark {
  const ScreenshotMark(this.tool, this.from, this.to);

  final MarkTool tool;
  final Offset from;
  final Offset to;

  /// The box spanned by the two corners.
  Rect get bounds => Rect.fromPoints(from, to);

  @override
  bool operator ==(Object other) =>
      other is ScreenshotMark &&
      other.tool == tool &&
      other.from == from &&
      other.to == to;

  @override
  int get hashCode => Object.hash(tool, from, to);

  @override
  String toString() => 'ScreenshotMark(${tool.name}, $from → $to)';
}

/// The pixel size of a PNG (from its `IHDR` chunk), or `null` if it is not a
/// PNG. It is read from the bytes without decoding, so the editor can lay out
/// the picture immediately.
Size? pngPixelSize(Uint8List png) {
  const signature = [137, 80, 78, 71, 13, 10, 26, 10];
  if (png.length < 24) return null;
  for (var i = 0; i < signature.length; i++) {
    if (png[i] != signature[i]) return null;
  }
  final data = ByteData.sublistView(png);
  final width = data.getUint32(16);
  final height = data.getUint32(20);
  if (width == 0 || height == 0) return null;
  return Size(width.toDouble(), height.toDouble());
}

/// Paints [marks] on [canvas] in picture coordinates with a line of [stroke]
/// pixels: the halo of every mark first, then the red, so a crossing line stays
/// red.
void paintMarks(Canvas canvas, Iterable<ScreenshotMark> marks, double stroke) {
  final list = marks.toList();
  final halo = Paint()
    ..color = DsMarkup.halo
    ..style = PaintingStyle.stroke
    ..strokeWidth = stroke * DsMarkup.haloFactor
    ..strokeCap = StrokeCap.round
    ..strokeJoin = StrokeJoin.round
    ..isAntiAlias = true;
  final line = Paint()
    ..color = DsMarkup.color
    ..style = PaintingStyle.stroke
    ..strokeWidth = stroke
    ..strokeCap = StrokeCap.round
    ..strokeJoin = StrokeJoin.round
    ..isAntiAlias = true;
  final fill = Paint()
    ..color = DsMarkup.color
    ..style = PaintingStyle.fill
    ..isAntiAlias = true;
  for (final m in list) {
    _paintOne(canvas, m, stroke, halo, null);
  }
  for (final m in list) {
    _paintOne(canvas, m, stroke, line, fill);
  }
}

void _paintOne(
  Canvas canvas,
  ScreenshotMark m,
  double stroke,
  Paint line,
  Paint? head,
) {
  switch (m.tool) {
    case MarkTool.oval:
      canvas.drawPath(ovalPath(m.bounds), line);
    case MarkTool.rect:
      canvas.drawRect(m.bounds, line);
    case MarkTool.arrow:
      final (shaftEnd, triangle) = _arrow(m.from, m.to, stroke);
      canvas.drawLine(m.from, shaftEnd, line);
      // The head is filled red; its outline (the halo, then the red with
      // round joins) gives it the same edge as the line.
      if (head != null) canvas.drawPath(triangle, head);
      canvas.drawPath(triangle, line);
  }
}

/// The outline of the oval inscribed in [box] as four cubic Bézier curves (the
/// radius is off by at most 0,03 %).
///
/// This does not use `drawOval`, `addOval` or an elliptical `RRect`: the
/// renderer of the Linux build (and so of the PNG burned there) has a fast path
/// for those shapes, and a stroked oval larger than about 500 px comes out
/// filled with red blocks or with gaps in its line (2880 × 1800 at the scale
/// 2.0). A general path goes through the general stroker, as the arrow does; a
/// stroked rectangle has no such fault (checked up to the whole screen,
/// `integration_test/markup_render_test.dart`).
Path ovalPath(Rect box) {
  // The control point of a quarter of a circle: 4/3 · (√2 − 1).
  const k = 0.5522847498307936;
  final c = box.center;
  final rx = box.width / 2;
  final ry = box.height / 2;
  return Path()
    ..moveTo(c.dx + rx, c.dy)
    ..cubicTo(
      c.dx + rx,
      c.dy + ry * k,
      c.dx + rx * k,
      c.dy + ry,
      c.dx,
      c.dy + ry,
    )
    ..cubicTo(
      c.dx - rx * k,
      c.dy + ry,
      c.dx - rx,
      c.dy + ry * k,
      c.dx - rx,
      c.dy,
    )
    ..cubicTo(
      c.dx - rx,
      c.dy - ry * k,
      c.dx - rx * k,
      c.dy - ry,
      c.dx,
      c.dy - ry,
    )
    ..cubicTo(
      c.dx + rx * k,
      c.dy - ry,
      c.dx + rx,
      c.dy - ry * k,
      c.dx + rx,
      c.dy,
    )
    ..close();
}

/// The end of the shaft and the head of an arrow from [from] to [to].
(Offset, Path) _arrow(Offset from, Offset to, double stroke) {
  final d = to - from;
  final length = d.distance;
  final dir = length == 0 ? const Offset(1, 0) : d / length;
  final normal = Offset(-dir.dy, dir.dx);
  // On a short arrow the head is at most half as long as the arrow.
  final headLength = math.min(
    stroke * DsMarkup.arrowHeadLength,
    math.max(length / 2, stroke),
  );
  final halfWidth =
      headLength * DsMarkup.arrowHeadHalfWidth / DsMarkup.arrowHeadLength;
  final base = to - dir * headLength;
  final path = Path()
    ..moveTo(to.dx, to.dy)
    ..lineTo(base.dx + normal.dx * halfWidth, base.dy + normal.dy * halfWidth)
    ..lineTo(base.dx - normal.dx * halfWidth, base.dy - normal.dy * halfWidth)
    ..close();
  // The shaft goes under the head, so their joint has no notch.
  return (base + dir * (headLength / 3), path);
}

/// [png] with [marks] burned in at its own resolution: the picture the
/// developers receive. Without marks, it is [png] itself.
Future<Uint8List> burnMarks(Uint8List png, List<ScreenshotMark> marks) async {
  if (marks.isEmpty) return png;
  final codec = await ui.instantiateImageCodec(png);
  ui.Image? source;
  ui.Image? result;
  ui.Picture? picture;
  try {
    source = (await codec.getNextFrame()).image;
    final size = Size(source.width.toDouble(), source.height.toDouble());
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder, Offset.zero & size)
      ..drawImage(source, Offset.zero, Paint());
    paintMarks(canvas, marks, DsMarkup.strokeOf(size));
    picture = recorder.endRecording();
    result = await picture.toImage(source.width, source.height);
    final data = await result.toByteData(format: ui.ImageByteFormat.png);
    if (data == null) throw StateError('PNG не закодовано');
    return data.buffer.asUint8List();
  } finally {
    source?.dispose();
    result?.dispose();
    picture?.dispose();
    codec.dispose();
  }
}
