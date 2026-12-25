// Tests `CellGrid` and `CellSheet`: the cells of a row are equally wide and as
// tall as its tallest one, an incomplete last row keeps its columns, and a grid
// that fills its place shares the height.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  List<Widget> cells(int count) => [
    for (var i = 0; i < count; i++)
      SizedBox(key: Key('cell-$i'), height: i == 1 ? 60 : 30),
  ];

  testWidgets('equal cells in rows, an incomplete row in its columns', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(width: 302, child: CellSheet(columns: 3, children: cells(5))),
    );
    final at = screen.first(CellSheetHarness.kind).grid.cells;
    expect({for (final c in at) c.width}, {CellGrid.cellWidth(302, 3)});
    expect(CellGrid.cellWidth(302, 3), 100);
    // The first row is as tall as its tallest cell; the second as its own.
    expect([for (final c in at) c.height], [60, 60, 60, 30, 30]);
    expect(at[1].left - at[0].right, DsLine.rule);
    expect(at[3].top - at[0].bottom, DsLine.rule);
    expect([at[3].left, at[4].left], [at[0].left, at[1].left]);
  });

  testWidgets('a grid that fills its place shares the height', (tester) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 201,
        height: 121,
        child: CellGrid(columns: 2, fill: true, children: cells(4)),
      ),
    );
    final at = screen.first(CellGridHarness.kind).cells;
    expect({for (final c in at) c.size}, {const Size(100, 60)});
  });

  test('how many cells of a width stand side by side', () {
    expect(CellGrid.fitting(302, 100), 3);
    expect(CellGrid.fitting(301, 100), 2);
    expect(CellGrid.fitting(99, 100), 0);
  });
}
