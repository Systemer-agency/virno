import 'package:material_ui/material_ui.dart';

import '../tokens/ds_tokens.dart';

/// The outline of a field: a sheet with a line around it, its label **inside**
/// above the value, as in a cell of a form on paper. Material puts the label of
/// an outlined field onto its border and cuts the border there; here the outline
/// is whole ([isOutline] is false for the decorator, which then gives the label
/// a line of its own).
class DsFieldBorder extends OutlineInputBorder {
  const DsFieldBorder({super.borderSide, super.borderRadius});

  @override
  bool get isOutline => false;

  @override
  DsFieldBorder copyWith({
    BorderSide? borderSide,
    BorderRadius? borderRadius,
    double? gapPadding,
  }) => DsFieldBorder(
    borderSide: borderSide ?? this.borderSide,
    borderRadius: borderRadius ?? this.borderRadius,
  );

  @override
  DsFieldBorder scale(double t) => DsFieldBorder(
    borderSide: borderSide.scale(t),
    borderRadius: borderRadius * t,
  );

  static DsFieldBorder _between(
    OutlineInputBorder a,
    OutlineInputBorder b,
    double t,
  ) => DsFieldBorder(
    borderSide: BorderSide.lerp(a.borderSide, b.borderSide, t),
    borderRadius: BorderRadius.lerp(a.borderRadius, b.borderRadius, t)!,
  );

  @override
  ShapeBorder? lerpFrom(ShapeBorder? a, double t) =>
      a is OutlineInputBorder ? _between(a, this, t) : super.lerpFrom(a, t);

  @override
  ShapeBorder? lerpTo(ShapeBorder? b, double t) =>
      b is OutlineInputBorder ? _between(this, b, t) : super.lerpTo(b, t);

  /// The line lies inside the box, so a thicker one (the focus) moves nothing.
  @override
  void paint(
    Canvas canvas,
    Rect rect, {
    double? gapStart,
    double gapExtent = 0.0,
    double gapPercentage = 0.0,
    TextDirection? textDirection,
  }) {
    if (borderSide.style == BorderStyle.none || borderSide.width == 0) return;
    canvas.drawRRect(
      borderRadius
          .resolve(textDirection)
          .toRRect(rect)
          .deflate(borderSide.width / 2),
      borderSide.toPaint(),
    );
  }
}

/// The width of the outline of a field: a line at rest, thicker with the focus
/// and for a field that must be filled.
abstract final class DsFieldLine {
  static const double rest = DsLine.rule;
  static const double strong = DsLine.block;
}
