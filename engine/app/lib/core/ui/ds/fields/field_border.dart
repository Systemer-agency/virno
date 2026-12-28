import 'package:material_ui/material_ui.dart';

import '../tokens/ds_tokens.dart';

/// The outline of a field: a small tile around the value, under the name of the
/// field ([room] is left free for it), and at its start a [mark], the «риска» of
/// the margin of an account book: here one writes. At rest the outline is quiet and the mark says the
/// state (free to fill in, waits to be filled in, wrong); with the keyboard the
/// outline turns to ink and the mark goes to its edge, over the whole height of the
/// field. A field that takes no value, and a search, have no mark.
///
/// Material puts the label of an outlined field onto its border and cuts the
/// border there; here the outline is whole and stands under the name
/// ([isOutline] is false for the decorator, which then gives the label a line of
/// its own).
class DsFieldBorder extends OutlineInputBorder {
  const DsFieldBorder({
    super.borderSide,
    super.borderRadius,
    this.mark,
    this.focused = false,
    this.room = 0,
  });

  /// The height over the tile left for the name of the field
  /// (`DsFieldStyle.labelled`): neither line nor fill is drawn there.
  final double room;

  /// The tile within [rect], under the name.
  Rect _tile(Rect rect) =>
      Rect.fromLTRB(rect.left, rect.top + room, rect.right, rect.bottom);

  @override
  Path getInnerPath(Rect rect, {TextDirection? textDirection}) =>
      super.getInnerPath(_tile(rect), textDirection: textDirection);

  @override
  Path getOuterPath(Rect rect, {TextDirection? textDirection}) =>
      super.getOuterPath(_tile(rect), textDirection: textDirection);

  @override
  void paintInterior(
    Canvas canvas,
    Rect rect,
    Paint paint, {
    TextDirection? textDirection,
  }) => super.paintInterior(
    canvas,
    _tile(rect),
    paint,
    textDirection: textDirection,
  );

  /// The colour of the mark at the start of the field; `null` for a field that
  /// takes no value.
  final Color? mark;

  /// Whether the keyboard is on the field: the mark is then its start edge.
  final bool focused;

  @override
  bool get isOutline => false;

  @override
  DsFieldBorder copyWith({
    BorderSide? borderSide,
    BorderRadius? borderRadius,
    double? gapPadding,
    Color? mark,
    bool? focused,
    double? room,
  }) => DsFieldBorder(
    borderSide: borderSide ?? this.borderSide,
    borderRadius: borderRadius ?? this.borderRadius,
    mark: mark ?? this.mark,
    focused: focused ?? this.focused,
    room: room ?? this.room,
  );

  @override
  DsFieldBorder scale(double t) => DsFieldBorder(
    borderSide: borderSide.scale(t),
    borderRadius: borderRadius * t,
    mark: mark,
    focused: focused,
    room: room,
  );

  static DsFieldBorder _between(
    OutlineInputBorder a,
    OutlineInputBorder b,
    double t,
  ) => DsFieldBorder(
    borderSide: BorderSide.lerp(a.borderSide, b.borderSide, t),
    borderRadius: BorderRadius.lerp(a.borderRadius, b.borderRadius, t)!,
    mark: Color.lerp(_markOf(a), _markOf(b), t),
    focused: _focusedOf(t < 0.5 ? a : b),
    room: _roomOf(t < 0.5 ? a : b),
  );

  static Color? _markOf(OutlineInputBorder b) =>
      b is DsFieldBorder ? b.mark : null;
  static bool _focusedOf(OutlineInputBorder b) =>
      b is DsFieldBorder && b.focused;
  static double _roomOf(OutlineInputBorder b) =>
      b is DsFieldBorder ? b.room : 0;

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
    final tile = _tile(rect);
    final box = borderRadius.resolve(textDirection).toRRect(tile);
    if (mark case final color?) {
      final rtl = textDirection == TextDirection.rtl;
      final paint = Paint()..color = color;
      if (focused) {
        const width = DsFieldMark.edge;
        canvas
          ..save()
          ..clipRRect(box)
          ..drawRect(
            Rect.fromLTWH(
              rtl ? tile.right - width : tile.left,
              tile.top,
              width,
              tile.height,
            ),
            paint,
          )
          ..restore();
      } else {
        canvas.drawRRect(
          DsFieldMark.at(tile, inset: DsFieldMark.inset, rtl: rtl),
          paint,
        );
      }
    }
    canvas.drawRRect(box.deflate(borderSide.width / 2), borderSide.toPaint());
  }

  @override
  bool operator ==(Object other) =>
      super == other &&
      other is DsFieldBorder &&
      other.mark == mark &&
      other.focused == focused &&
      other.room == room;

  @override
  int get hashCode => Object.hash(super.hashCode, mark, focused, room);
}

/// The «риска», the mark of virno for what one works with now: at the start of a
/// field to write in ([DsFieldBorder.mark]) and of the current tab. It stands in the
/// padding, so it takes no room from the text.
abstract final class DsFieldMark {
  static const double width = 3;

  /// From the edge to the mark.
  static const double start = 5;

  /// The room over and under the mark of a field.
  static const double inset = 12;

  /// The width of the mark as the edge of a field with the keyboard.
  static const double edge = 6;

  /// The mark at the start of [box], [inset] from its top and its foot.
  static RRect at(Rect box, {required double inset, bool rtl = false}) {
    final left = rtl ? box.right - start - width : box.left + start;
    return RRect.fromLTRBR(
      left,
      box.top + inset,
      left + width,
      box.bottom - inset,
      const Radius.circular(width / 2),
    );
  }
}

/// The width of the outline of a field: a line at rest, thicker with the focus
/// and for a field that must be filled.
abstract final class DsFieldLine {
  static const double rest = DsLine.rule;
  static const double strong = DsLine.block;
}
