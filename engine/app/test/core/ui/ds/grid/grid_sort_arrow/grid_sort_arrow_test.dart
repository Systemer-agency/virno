// Tests `GridSortArrow`: ↑ for ascending, ↓ for descending, one size in every
// grid.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the arrow shows the direction at the grid size', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          GridSortArrow(key: Key('up'), ascending: true),
          GridSortArrow(key: Key('down'), ascending: false),
        ],
      ),
    );
    final up = screen.byKey(GridSortArrowHarness.kind, const Key('up'));
    final down = screen.byKey(GridSortArrowHarness.kind, const Key('down'));
    expect((up.ascending, up.icon), (true, Icons.arrow_upward));
    expect((down.ascending, down.icon), (false, Icons.arrow_downward));
    expect(up.iconSize, DsGrid.sortArrowSize);
    expect(down.iconSize, DsGrid.sortArrowSize);
  });

  testWidgets('the number of a key stands by the arrow, out of its way', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const Padding(
        padding: EdgeInsets.all(20),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            GridSortArrow(key: Key('one'), ascending: true),
            SizedBox(width: 20),
            GridSortArrow(key: Key('after'), ascending: true, rank: 2),
            SizedBox(width: 20),
            GridSortArrow(
              key: Key('before'),
              ascending: false,
              rank: 3,
              rankBefore: true,
            ),
          ],
        ),
      ),
    );
    final one = screen.byKey(GridSortArrowHarness.kind, const Key('one'));
    final after = screen.byKey(GridSortArrowHarness.kind, const Key('after'));
    final before = screen.byKey(GridSortArrowHarness.kind, const Key('before'));
    expect(one.rank, isNull);
    expect(after.rank, 2);
    expect(before.rank, 3);
    // The arrow keeps its size: the number takes no space of its own.
    expect(after.rect.size, const Size.square(DsGrid.sortArrowSize));
    expect(after.rankRect!.left, greaterThan(after.rect.center.dx));
    expect(after.rankRect!.top, lessThan(after.rect.top));
    expect(before.rankRect!.right, lessThan(before.rect.center.dx));
  });
}
