import 'dart:math' as math;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

/// A row of panels that all get the height of the tallest one (the state of
/// the period on the dashboard, the tiles of «Ключові залишки»).
///
/// [IntrinsicHeight] cannot do it here: panels contain [LayoutBuilder]s
/// (`ClosingMonthGrid`), which do not report intrinsic sizes. This render
/// object lays every child out twice instead: once with an unbounded height
/// to learn its natural height, then with that height as the minimum.
///
/// Children share the width by [flex] (equal shares when `null`), separated
/// by [gap].
class EqualHeightRow extends MultiChildRenderObjectWidget {
  const EqualHeightRow({
    super.key,
    required super.children,
    this.gap = 12,
    this.flex,
  }) : assert(flex == null || flex.length == children.length);

  final double gap;
  final List<int>? flex;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      RenderEqualHeightRow(gap, flex);

  @override
  void updateRenderObject(
    BuildContext context,
    RenderEqualHeightRow renderObject,
  ) {
    renderObject
      ..gap = gap
      ..flex = flex;
  }
}

class _EqualHeightParentData extends ContainerBoxParentData<RenderBox> {}

class RenderEqualHeightRow extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _EqualHeightParentData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _EqualHeightParentData> {
  RenderEqualHeightRow(this._gap, [this._flex]);

  double _gap;
  set gap(double v) {
    if (v == _gap) return;
    _gap = v;
    markNeedsLayout();
  }

  List<int>? _flex;
  set flex(List<int>? v) {
    if (listEquals(v, _flex)) return;
    _flex = v;
    markNeedsLayout();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _EqualHeightParentData) {
      child.parentData = _EqualHeightParentData();
    }
  }

  List<double> _widths(double total) {
    final n = childCount;
    if (n == 0) return const [];
    final flex = _flex ?? List<int>.filled(n, 1);
    final sum = flex.fold<int>(0, (a, b) => a + b);
    final free = math.max(0.0, total - _gap * (n - 1));
    return [for (final f in flex) free * f / sum];
  }

  @override
  void performLayout() {
    final width = constraints.maxWidth;
    final widths = _widths(width);
    var height = 0.0;
    var child = firstChild;
    var i = 0;
    while (child != null) {
      child.layout(
        BoxConstraints.tightFor(width: widths[i]),
        parentUsesSize: true,
      );
      height = math.max(height, child.size.height);
      child = childAfter(child);
      i++;
    }
    height = constraints.constrainHeight(height);
    var x = 0.0;
    var rowHeight = height;
    child = firstChild;
    i = 0;
    while (child != null) {
      // Not tight in height: a tight child would become a relayout
      // boundary and later lay itself out alone (data loaded) within the
      // stale height instead of letting this row grow.
      child.layout(
        BoxConstraints(
          minWidth: widths[i],
          maxWidth: widths[i],
          minHeight: height,
        ),
        parentUsesSize: true,
      );
      rowHeight = math.max(rowHeight, child.size.height);
      (child.parentData! as _EqualHeightParentData).offset = Offset(x, 0);
      x += widths[i] + _gap;
      child = childAfter(child);
      i++;
    }
    size = constraints.constrain(Size(width, rowHeight));
  }

  @override
  void paint(PaintingContext context, Offset offset) =>
      defaultPaint(context, offset);

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);

  @override
  double computeMinIntrinsicHeight(double width) => 0;

  @override
  double computeMaxIntrinsicHeight(double width) => 0;

  @override
  double computeMinIntrinsicWidth(double height) => 0;

  @override
  double computeMaxIntrinsicWidth(double height) => 0;
}
