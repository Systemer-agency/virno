import 'package:material_ui/material_ui.dart';

import '../tokens/ds_tokens.dart';

/// The edge of a block of a page: a line of ink above its start and an even line
/// around the rest, as a register on paper ([DsLine.block], [DsLine.rule]). The
/// ends of the ink line are square, the lower corners are those of a sheet.
@immutable
class DsBlockBorder extends ShapeBorder {
  const DsBlockBorder({
    required this.start,
    required this.line,
    required this.radius,
  });

  /// The edge of a block in the colours of [scheme].
  DsBlockBorder.of(ColorScheme scheme, {required double radius})
    : this(
        start: scheme.onSurface,
        line: scheme.outlineVariant,
        radius: radius,
      );

  /// The colour of the line above the start.
  final Color start;

  /// The colour of the lines around the rest.
  final Color line;

  /// The radius of the lower corners.
  final double radius;

  @override
  EdgeInsetsGeometry get dimensions => EdgeInsets.zero;

  RRect _sheet(Rect rect) => RRect.fromRectAndCorners(
    rect,
    bottomLeft: Radius.circular(radius),
    bottomRight: Radius.circular(radius),
  );

  @override
  Path getOuterPath(Rect rect, {TextDirection? textDirection}) =>
      Path()..addRRect(_sheet(rect));

  @override
  Path getInnerPath(Rect rect, {TextDirection? textDirection}) =>
      getOuterPath(rect, textDirection: textDirection);

  @override
  void paint(Canvas canvas, Rect rect, {TextDirection? textDirection}) {
    canvas
      ..drawRRect(
        _sheet(rect).deflate(DsLine.rule / 2),
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = DsLine.rule
          ..color = line,
      )
      ..drawRect(
        Rect.fromLTWH(rect.left, rect.top, rect.width, DsLine.block),
        Paint()..color = start,
      );
  }

  @override
  ShapeBorder scale(double t) =>
      DsBlockBorder(start: start, line: line, radius: radius * t);

  @override
  bool operator ==(Object other) =>
      other is DsBlockBorder &&
      other.start == start &&
      other.line == line &&
      other.radius == radius;

  @override
  int get hashCode => Object.hash(start, line, radius);
}
