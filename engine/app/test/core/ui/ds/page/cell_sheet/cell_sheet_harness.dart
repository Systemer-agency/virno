import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `CellGrid`: equal cells parted by even lines.
class CellGridHarness extends Harness {
  CellGridHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CellGridHarness>(
    'клітинки',
    _isGrid,
    CellGridHarness.new,
  );

  static bool _isGrid(Widget w) => w is CellGrid;

  /// The rectangles of the cells, in the order of the children.
  List<Rect> get cells => [
    for (final cell in widgetAs<CellGrid>().children)
      tester.getRect(inside(find.byWidget(cell))),
  ];
}

/// `CellTiles`: equal small tiles side by side.
class CellTilesHarness extends Harness {
  CellTilesHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CellTilesHarness>(
    'плитки',
    _isTiles,
    CellTilesHarness.new,
  );

  static bool _isTiles(Widget w) => w is CellTiles;

  /// The rectangles of the tiles, in the order of the children.
  List<Rect> get tiles => [
    for (final child in widgetAs<CellTiles>().children)
      tester.getRect(inside(find.byWidget(child))),
  ];
}
