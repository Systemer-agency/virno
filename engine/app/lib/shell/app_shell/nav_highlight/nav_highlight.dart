import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';

/// How the selected entry of the side menu is marked: a tab of the colour [fill]
/// that runs into the page at the end of the menu. Its corners at the start are
/// eased by [radius], and so are the two where it meets the page.
@immutable
class NavMark {
  const NavMark({required this.fill, required this.radius});

  final Color fill;
  final double radius;

  @override
  bool operator ==(Object other) =>
      other is NavMark && other.fill == fill && other.radius == radius;

  @override
  int get hashCode => Object.hash(fill, radius);
}

/// The entries of the side menu one under another with one mark under them: a tab
/// behind the [selected] entry that runs into the page. When another section opens, the mark slides from the old entry to the new one ([DsDuration.navSelect],
/// [DsMotion.standard]), so the eye follows where the user went. It is painted,
/// not laid out: nothing moves in the menu, and the entries take the press from
/// the first frame. With system animations off it is in its place immediately.
class NavHighlight extends StatefulWidget {
  const NavHighlight({
    super.key,
    required this.selected,
    required this.mark,
    required this.inset,
    this.leads = const [],
    required this.children,
  });

  /// The index of the selected entry; `null` for none (no mark).
  final int? selected;
  final NavMark? mark;

  /// The margin of the mark inside the box of an entry.
  final EdgeInsets inset;

  /// The room each entry has over itself (the line before a part of the menu),
  /// which the mark leaves out; an entry past the end of the list has none.
  final List<double> leads;
  final List<Widget> children;

  @override
  State<NavHighlight> createState() => NavHighlightState();
}

class NavHighlightState extends State<NavHighlight>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller = AnimationController(
    vsync: this,
    duration: DsDuration.navSelect,
    value: 1,
  );
  late final Animation<double> _curve = CurvedAnimation(
    parent: _controller,
    curve: DsMotion.standard,
  );

  /// Whether the mark is on its way to the selected entry.
  bool get isMoving => _controller.isAnimating;

  @override
  void didUpdateWidget(NavHighlight oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.selected == widget.selected ||
        oldWidget.selected == null ||
        widget.selected == null) {
      return;
    }
    if (DsMotion.reduced(context)) {
      _controller.value = 1;
    } else {
      _controller.forward(from: 0);
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _NavColumn(
    selected: widget.selected,
    mark: widget.mark,
    inset: widget.inset,
    leads: widget.leads,
    motion: _curve,
    children: widget.children,
  );
}

class _NavColumn extends Column {
  const _NavColumn({
    required this.selected,
    required this.mark,
    required this.inset,
    required this.leads,
    required this.motion,
    super.children,
  }) : super(
         mainAxisSize: MainAxisSize.min,
         crossAxisAlignment: CrossAxisAlignment.stretch,
       );

  final int? selected;
  final NavMark? mark;
  final EdgeInsets inset;
  final List<double> leads;
  final Animation<double> motion;

  @override
  RenderFlex createRenderObject(BuildContext context) => RenderNavColumn(
    selected: selected,
    mark: mark,
    inset: inset,
    leads: leads,
    motion: motion,
    textDirection: getEffectiveTextDirection(context),
  );

  @override
  void updateRenderObject(
    BuildContext context,
    covariant RenderNavColumn renderObject,
  ) {
    super.updateRenderObject(context, renderObject);
    renderObject
      ..inset = inset
      ..leads = leads
      ..motion = motion
      ..mark = mark
      ..selected = selected;
  }
}

/// The column of [NavHighlight]: a [RenderFlex] that paints the mark under its
/// children.
class RenderNavColumn extends RenderFlex {
  RenderNavColumn({
    required this._selected,
    required this._mark,
    required this._inset,
    required this._leads,
    required this._motion,
    super.textDirection,
  }) : super(
         direction: Axis.vertical,
         mainAxisSize: MainAxisSize.min,
         crossAxisAlignment: CrossAxisAlignment.stretch,
       );

  int? _selected;
  int? get selected => _selected;
  set selected(int? value) {
    if (value == _selected) return;
    // The way starts where the mark is drawn now, also in the middle of the
    // previous one.
    _fromRect = _drawnRect;
    _fromMark = _drawnMark;
    _selected = value;
    markNeedsPaint();
  }

  NavMark? _mark;
  NavMark? get mark => _mark;
  set mark(NavMark? value) {
    if (value == _mark) return;
    _mark = value;
    markNeedsPaint();
  }

  EdgeInsets _inset;
  set inset(EdgeInsets value) {
    if (value == _inset) return;
    _inset = value;
    markNeedsPaint();
  }

  List<double> _leads;
  set leads(List<double> value) {
    if (listEquals(value, _leads)) return;
    _leads = value;
    markNeedsPaint();
  }

  Animation<double> _motion;
  set motion(Animation<double> value) {
    if (identical(value, _motion)) return;
    if (attached) _motion.removeListener(markNeedsPaint);
    _motion = value;
    if (attached) _motion.addListener(markNeedsPaint);
    markNeedsPaint();
  }

  Rect? _fromRect;
  NavMark? _fromMark;
  Rect? _drawnRect;
  NavMark? _drawnMark;

  /// The mark as it was drawn last, in the coordinates of the column.
  Rect? get drawnRect => _drawnRect;

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _motion.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _motion.removeListener(markNeedsPaint);
    super.detach();
  }

  /// Where the mark of the entry [index] belongs, in the coordinates of the
  /// column: the box of the entry less its margin; `null` without such an entry.
  Rect? markRectOf(int? index) {
    if (index == null) return null;
    RenderBox? child = firstChild;
    for (var i = 0; child != null; i++) {
      if (i == index) {
        final at = (child.parentData! as FlexParentData).offset;
        final rect = _inset.deflateRect(at & child.size);
        final lead = i < _leads.length ? _leads[i] : 0.0;
        return Rect.fromLTRB(
          rect.left,
          rect.top + lead,
          rect.right,
          rect.bottom,
        );
      }
      child = childAfter(child);
    }
    return null;
  }

  /// The outline of the mark over [rect]: the corners at the start eased, and at
  /// the end, where the page begins, a curve over the entry and one under it.
  static Path outlineOf(Rect rect, double radius) {
    final r = Radius.circular(radius);
    final corner = Radius.circular(math.min(radius, rect.height / 2));
    return Path()
      ..moveTo(rect.right, rect.top - radius)
      ..arcToPoint(Offset(rect.right - radius, rect.top), radius: r)
      ..lineTo(rect.left + corner.x, rect.top)
      ..arcToPoint(
        Offset(rect.left, rect.top + corner.y),
        radius: corner,
        clockwise: false,
      )
      ..lineTo(rect.left, rect.bottom - corner.y)
      ..arcToPoint(
        Offset(rect.left + corner.x, rect.bottom),
        radius: corner,
        clockwise: false,
      )
      ..lineTo(rect.right - radius, rect.bottom)
      ..arcToPoint(Offset(rect.right, rect.bottom + radius), radius: r)
      ..close();
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final home = markRectOf(_selected);
    final mark = _mark;
    if (home == null || mark == null) {
      _drawnRect = null;
      _drawnMark = null;
    } else {
      final t = _motion.value;
      final from = _fromRect;
      final rect = t >= 1 || from == null ? home : Rect.lerp(from, home, t)!;
      final before = _fromMark;
      final fill = t >= 1 || before == null
          ? mark.fill
          : Color.lerp(before.fill, mark.fill, t)!;
      _drawnRect = rect;
      _drawnMark = NavMark(fill: fill, radius: mark.radius);
      final canvas = context.canvas;
      canvas.drawPath(
        outlineOf(rect.shift(offset), mark.radius),
        Paint()..color = fill,
      );
    }
    super.paint(context, offset);
  }
}
