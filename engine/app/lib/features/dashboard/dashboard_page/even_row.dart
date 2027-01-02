import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// Tiles side by side, all as high as the highest one. Each has its share of the
/// width ([flex]), so what is in them may measure its own room (a `LayoutBuilder`,
/// which an `IntrinsicHeight` cannot hold).
class EvenRow extends MultiChildRenderObjectWidget {
  const EvenRow({
    super.key,
    required this.flex,
    required this.gap,
    required super.children,
  });

  final List<int> flex;
  final double gap;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderEvenRow(flex, gap);

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) {
    (renderObject as _RenderEvenRow)
      ..flex = flex
      ..gap = gap;
  }
}

class _EvenRowData extends ContainerBoxParentData<RenderBox> {}

class _RenderEvenRow extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _EvenRowData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _EvenRowData> {
  _RenderEvenRow(this._flex, this._gap);

  List<int> _flex;
  set flex(List<int> value) {
    if (listEquals(value, _flex)) return;
    _flex = value;
    markNeedsLayout();
  }

  double _gap;
  set gap(double value) {
    if (value == _gap) return;
    _gap = value;
    markNeedsLayout();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _EvenRowData) child.parentData = _EvenRowData();
  }

  @override
  void performLayout() {
    final width = constraints.maxWidth;
    final tiles = getChildrenAsList();
    final parts = _flex.fold(0, (sum, f) => sum + f);
    final room = width - _gap * (tiles.length - 1);
    final widths = [for (final f in _flex) room * f / parts];
    var high = 0.0;
    for (final (i, tile) in tiles.indexed) {
      tile.layout(
        BoxConstraints.tightFor(width: widths[i]),
        parentUsesSize: true,
      );
      high = math.max(high, tile.size.height);
    }
    var left = 0.0;
    for (final (i, tile) in tiles.indexed) {
      if (tile.size.height < high) {
        tile.layout(
          BoxConstraints.tightFor(width: widths[i], height: high),
          parentUsesSize: true,
        );
      }
      (tile.parentData! as _EvenRowData).offset = Offset(left, 0);
      left += widths[i] + _gap;
    }
    size = constraints.constrain(Size(width, high));
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);

  @override
  void paint(PaintingContext context, Offset offset) =>
      defaultPaint(context, offset);
}
