import 'dart:math' as math;

import 'package:flutter/foundation.dart' show precisionErrorTolerance;
import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';
import '../button_style.dart';

/// A row of commands above a list, form or report, with the standard gap
/// between buttons ([DsSpace.md]) and wrapping in a narrow window; [trailing]
/// sits at the right edge (refresh, help).
///
/// It wraps like a `Wrap`, with two rules for a command bar:
/// - a command that draws nothing (zero width: an `ActionButtons` whose buttons
///   are all folded into «⋮», a «⋮» with nothing to show) gets no gap beside
///   it;
/// - the last command is never alone on a line: if the bar wraps and its last
///   line would hold only that command (a phone's «⋮» under «Період» and
///   «Можливості»), the command before it moves down with it, if the two fit.
///
/// All buttons of a bar but the filled one have the quiet edge of a field, so of
/// a row of commands the eye takes the main one first ([DsButtonStyle.inBar]).
class ActionBar extends StatelessWidget {
  const ActionBar({
    super.key,
    required this.children,
    this.trailing = const [],
    this.compact = false,
  });

  /// Smaller buttons with smaller text ([DsSize.compactButton]): the commands of
  /// a low window, which must not push the rows of a table out of sight. The
  /// bars inside are compact too.
  final bool compact;

  final List<Widget> children;
  final List<Widget> trailing;

  /// Gap between the commands of a bar.
  static const double spacing = DsSpace.md;

  @override
  Widget build(BuildContext context) {
    final small =
        compact ||
        (context.dependOnInheritedWidgetOfExactType<_Compact>()?.value ??
            false);
    // Always the same widgets, so a resize keeps the state of the buttons.
    return _Compact(value: small, child: _bar(context, small));
  }

  Widget _bar(BuildContext context, bool small) {
    final lead = _CommandWrap(
      spacing: spacing,
      runSpacing: DsSpace.xs,
      children: children,
    );
    if (trailing.isEmpty) {
      return DsButtonStyle.inBar(context, lead, compact: small);
    }
    // Level at the bottom, so that buttons stand beside the box of a field of
    // [trailing], under the room of its name; each side is as high as a button
    // at least, and centres what is lower.
    Widget side(Widget child) => ConstrainedBox(
      constraints: const BoxConstraints(minHeight: DsSize.control),
      child: child,
    );
    final bar = Row(
      crossAxisAlignment: CrossAxisAlignment.end,
      children: [
        Expanded(
          child: Align(
            alignment: AlignmentDirectional.centerStart,
            heightFactor: 1,
            child: side(lead),
          ),
        ),
        const SizedBox(width: spacing),
        side(_CommandWrap(spacing: spacing, runSpacing: 0, children: trailing)),
      ],
    );
    return DsButtonStyle.inBar(context, bar, compact: small);
  }
}

/// Tells the bars inside a compact one to be compact too ([ActionBar.compact]).
class _Compact extends InheritedWidget {
  const _Compact({required this.value, required super.child});

  final bool value;

  @override
  bool updateShouldNotify(_Compact old) => value != old.value;
}

/// The commands in lines, each centred across its line ([ActionBar]). In a line
/// with a field and the name over it, they are centred on the box of the field.
class _CommandWrap extends MultiChildRenderObjectWidget {
  const _CommandWrap({
    required this.spacing,
    required this.runSpacing,
    super.children,
  });

  final double spacing;
  final double runSpacing;

  @override
  _RenderCommandWrap createRenderObject(BuildContext context) =>
      _RenderCommandWrap(spacing, runSpacing, Directionality.of(context));

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderCommandWrap renderObject,
  ) {
    renderObject
      ..spacing = spacing
      ..runSpacing = runSpacing
      ..textDirection = Directionality.of(context);
  }
}

class _CommandData extends ContainerBoxParentData<RenderBox> {}

class _RenderCommandWrap extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _CommandData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _CommandData> {
  _RenderCommandWrap(this._spacing, this._runSpacing, this._textDirection);

  double _spacing;
  set spacing(double value) {
    if (value == _spacing) return;
    _spacing = value;
    markNeedsLayout();
  }

  double _runSpacing;
  set runSpacing(double value) {
    if (value == _runSpacing) return;
    _runSpacing = value;
    markNeedsLayout();
  }

  TextDirection _textDirection;
  set textDirection(TextDirection value) {
    if (value == _textDirection) return;
    _textDirection = value;
    markNeedsLayout();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _CommandData) child.parentData = _CommandData();
  }

  List<RenderBox> get _children {
    final list = <RenderBox>[];
    var child = firstChild;
    while (child != null) {
      list.add(child);
      child = childAfter(child);
    }
    return list;
  }

  /// The lines of [sizes] in [maxWidth]: the indexes of each line, the
  /// commands of no width in the line where they fall, with no gap.
  List<List<int>> _lines(List<Size> sizes, double maxWidth) {
    final lines = <List<int>>[];
    var line = <int>[];
    var x = 0.0;
    var drawn = false; // the line has a command of some width
    for (final (i, size) in sizes.indexed) {
      if (size.width <= 0) {
        line.add(i);
        continue;
      }
      final next = drawn ? x + _spacing + size.width : size.width;
      if (drawn && next > maxWidth + precisionErrorTolerance) {
        lines.add(line);
        line = [i];
        x = size.width;
      } else {
        line.add(i);
        x = next;
      }
      drawn = true;
    }
    if (line.isNotEmpty) lines.add(line);
    _keepLastCompany(lines, sizes, maxWidth);
    return lines;
  }

  /// If the last command is alone on the last line, it brings down the one
  /// before it, unless that one starts its own line or the two do not fit.
  void _keepLastCompany(
    List<List<int>> lines,
    List<Size> sizes,
    double maxWidth,
  ) {
    if (lines.length < 2) return;
    bool wide(int i) => sizes[i].width > 0;
    final last = lines.last;
    final before = lines[lines.length - 2];
    final lastDrawn = last.where(wide).toList();
    final beforeDrawn = before.where(wide).toList();
    if (lastDrawn.length != 1 || beforeDrawn.length < 2) return;
    final moving = beforeDrawn.last;
    final together =
        sizes[moving].width + _spacing + sizes[lastDrawn.single].width;
    if (together > maxWidth + precisionErrorTolerance) return;
    final at = before.indexOf(moving);
    last.insertAll(0, before.sublist(at));
    before.removeRange(at, before.length);
  }

  /// Lays out the lines and returns the size of the whole; with [place], also
  /// sets the offset of every child.
  Size _arrange(
    List<Size> sizes,
    BoxConstraints constraints, {
    List<RenderBox>? place,
  }) {
    final lines = _lines(sizes, constraints.maxWidth);
    final widths = <double>[];
    final heights = <double>[];
    for (final line in lines) {
      var w = 0.0;
      var h = 0.0;
      var drawn = false;
      for (final i in line) {
        final s = sizes[i];
        h = math.max(h, s.height);
        if (s.width <= 0) continue;
        w += drawn ? _spacing + s.width : s.width;
        drawn = true;
      }
      widths.add(w);
      heights.add(h);
    }
    if (heights.length == 1) {
      heights[0] = math.max(heights[0], constraints.minHeight);
    }
    final width = widths.fold(0.0, math.max);
    final height =
        heights.fold(0.0, (a, b) => a + b) +
        _runSpacing * math.max(0, lines.length - 1);
    final size = constraints.constrain(Size(width, height));
    if (place == null) return size;
    var y = 0.0;
    for (final (l, line) in lines.indexed) {
      var x = 0.0;
      var drawn = false;
      for (final i in line) {
        final s = sizes[i];
        if (s.width > 0 && drawn) x += _spacing;
        final dx = _textDirection == TextDirection.rtl
            ? size.width - x - s.width
            : x;
        var top = (heights[l] - s.height) / 2;
        if (heights[l] >= DsSize.control + DsSize.fieldLabel) {
          final onBox = heights[l] - DsSize.control / 2 - s.height / 2;
          top = math.max(0, math.min(onBox, heights[l] - s.height));
        }
        (place[i].parentData! as _CommandData).offset = Offset(dx, y + top);
        if (s.width > 0) {
          x += s.width;
          drawn = true;
        }
      }
      y += heights[l] + _runSpacing;
    }
    return size;
  }

  BoxConstraints _childConstraints(BoxConstraints constraints) =>
      BoxConstraints(maxWidth: constraints.maxWidth);

  @override
  Size computeDryLayout(covariant BoxConstraints constraints) {
    final inner = _childConstraints(constraints);
    return _arrange([
      for (final c in _children) c.getDryLayout(inner),
    ], constraints);
  }

  @override
  void performLayout() {
    final children = _children;
    final inner = _childConstraints(constraints);
    for (final c in children) {
      c.layout(inner, parentUsesSize: true);
    }
    size = _arrange(
      [for (final c in children) c.size],
      constraints,
      place: children,
    );
  }

  @override
  double computeMinIntrinsicWidth(double height) => _children.fold(
    0.0,
    (w, c) => math.max(w, c.getMinIntrinsicWidth(double.infinity)),
  );

  @override
  double computeMaxIntrinsicWidth(double height) {
    var w = 0.0;
    var drawn = false;
    for (final c in _children) {
      final cw = c.getMaxIntrinsicWidth(double.infinity);
      if (cw <= 0) continue;
      w += drawn ? _spacing + cw : cw;
      drawn = true;
    }
    return w;
  }

  double _intrinsicHeight(double width, {required bool max}) {
    final sizes = [
      for (final c in _children)
        () {
          final cw = math.min(c.getMaxIntrinsicWidth(double.infinity), width);
          return Size(
            cw,
            max ? c.getMaxIntrinsicHeight(cw) : c.getMinIntrinsicHeight(cw),
          );
        }(),
    ];
    return _arrange(sizes, BoxConstraints(maxWidth: width)).height;
  }

  @override
  double computeMinIntrinsicHeight(double width) =>
      _intrinsicHeight(width, max: false);

  @override
  double computeMaxIntrinsicHeight(double width) =>
      _intrinsicHeight(width, max: true);

  @override
  double? computeDistanceToActualBaseline(TextBaseline baseline) =>
      defaultComputeDistanceToHighestActualBaseline(baseline);

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);

  @override
  void paint(PaintingContext context, Offset offset) =>
      defaultPaint(context, offset);
}
