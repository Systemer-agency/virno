import 'dart:ui' show lerpDouble;

import 'package:material_ui/material_ui.dart';

/// The border of a field with the keyboard: the outline of a field and a soft
/// ring of its colour around it. The ring is painted outside the box and takes
/// no room in the layout, so a field that gets the focus does not move the form;
/// it keeps the gap of the floating label, as the outline does.
///
/// The decorator animates one border into another ([lerpFrom], [lerpTo]), and
/// the ring grows and fades with the outline ([level]).
class DsFocusBorder extends OutlineInputBorder {
  const DsFocusBorder({
    super.borderSide,
    super.borderRadius,
    super.gapPadding,
    this.level = 1,
  });

  /// How much of the ring is there: 1 with the focus, 0 without it.
  final double level;

  /// The width of the ring and its opacity over the colour of the outline.
  static const double ringWidth = 3;
  static const double ringOpacity = 0.18;

  @override
  DsFocusBorder copyWith({
    BorderSide? borderSide,
    BorderRadius? borderRadius,
    double? gapPadding,
    double? level,
  }) => DsFocusBorder(
    borderSide: borderSide ?? this.borderSide,
    borderRadius: borderRadius ?? this.borderRadius,
    gapPadding: gapPadding ?? this.gapPadding,
    level: level ?? this.level,
  );

  @override
  DsFocusBorder scale(double t) => DsFocusBorder(
    borderSide: borderSide.scale(t),
    borderRadius: borderRadius * t,
    gapPadding: gapPadding * t,
    level: level * t,
  );

  static double _levelOf(ShapeBorder? border) => switch (border) {
    DsFocusBorder(:final level) => level,
    _ => 0,
  };

  static DsFocusBorder _between(
    OutlineInputBorder a,
    OutlineInputBorder b,
    double t,
  ) => DsFocusBorder(
    borderSide: BorderSide.lerp(a.borderSide, b.borderSide, t),
    borderRadius: BorderRadius.lerp(a.borderRadius, b.borderRadius, t)!,
    gapPadding: b.gapPadding,
    level: lerpDouble(_levelOf(a), _levelOf(b), t)!,
  );

  @override
  ShapeBorder? lerpFrom(ShapeBorder? a, double t) =>
      a is OutlineInputBorder ? _between(a, this, t) : super.lerpFrom(a, t);

  @override
  ShapeBorder? lerpTo(ShapeBorder? b, double t) =>
      b is OutlineInputBorder ? _between(this, b, t) : super.lerpTo(b, t);

  @override
  void paint(
    Canvas canvas,
    Rect rect, {
    double? gapStart,
    double gapExtent = 0.0,
    double gapPercentage = 0.0,
    TextDirection? textDirection,
  }) {
    final color = borderSide.color;
    if (level > 0 && color.a > 0) {
      OutlineInputBorder(
        borderSide: BorderSide(
          color: color.withValues(alpha: color.a * ringOpacity * level),
          width: ringWidth,
        ),
        borderRadius: borderRadius + BorderRadius.circular(ringWidth),
        gapPadding: gapPadding,
      ).paint(
        canvas,
        rect.inflate(ringWidth),
        gapStart: gapStart == null ? null : gapStart + ringWidth,
        gapExtent: gapExtent,
        gapPercentage: gapPercentage,
        textDirection: textDirection,
      );
    }
    super.paint(
      canvas,
      rect,
      gapStart: gapStart,
      gapExtent: gapExtent,
      gapPercentage: gapPercentage,
      textDirection: textDirection,
    );
  }

  @override
  bool operator ==(Object other) =>
      super == other && other is DsFocusBorder && other.level == level;

  @override
  int get hashCode => Object.hash(super.hashCode, level);
}

/// The width of the outline of a field: a hairline at rest, thicker with the
/// focus and for a field that must be filled.
abstract final class DsFieldLine {
  static const double rest = 1;
  static const double strong = 1.5;
}
