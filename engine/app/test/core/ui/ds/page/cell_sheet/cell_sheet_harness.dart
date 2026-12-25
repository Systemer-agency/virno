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

/// `CellSheet`: a grid of cells on a sheet of its own.
class CellSheetHarness extends Harness {
  CellSheetHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CellSheetHarness>(
    'аркуш клітинок',
    _isSheet,
    CellSheetHarness.new,
  );

  static bool _isSheet(Widget w) => w is CellSheet;

  CellGridHarness get grid => first(CellGridHarness.kind);
}
