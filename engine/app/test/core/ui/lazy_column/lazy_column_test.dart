// Tests `LazyColumn`, a full-height column in an ancestor's scroll that builds
// only the items near the visible part (the cards of a long table part on a
// phone):
// * the column is as tall as all its items, so the scroll has its full length;
// * the items within reach follow the scroll;
// * the kept items are always built, at their own height, and the items after
//   them are placed according to that height;
// * without a scroll above it, the column builds every item.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/lazy_column/lazy_column.dart';

import '../ds/gallery_harness.dart';
import 'lazy_column_harness.dart';

const _extent = 40.0;

Widget _item(BuildContext context, int i, {Set<int> tall = const {}}) =>
    SizedBox(
      height: tall.contains(i) ? 200 : _extent,
      child: Text('Рядок ${i + 1}'),
    );

Widget _inScroll(int count, {Set<int> keep = const {}}) => SizedBox(
  width: 300,
  height: 600,
  child: CustomScrollView(
    slivers: [
      const SliverToBoxAdapter(child: SizedBox(height: 100)),
      SliverToBoxAdapter(
        child: LazyColumn(
          itemCount: count,
          itemExtent: _extent,
          keep: keep,
          cacheExtent: 200,
          itemBuilder: (context, i) => _item(context, i, tall: keep),
        ),
      ),
    ],
  ),
);

void main() {
  testWidgets('only the items near the part in view are built; the column '
      'keeps its full height; the reach follows the scroll', (tester) async {
    final screen = await pumpComponent(tester, _inScroll(500));
    final column = screen.first(LazyColumnHarness.kind);
    expect(column.size.height, 500 * _extent);
    // 600 of view less 100 above the column, and 200 below it
    expect(column.built.first, 0);
    expect(column.built.last, inInclusiveRange(17, 19));
    expect(column.item(0).text, 'Рядок 1');
    expect(column.item(100).exists, isFalse);

    await column.scrollBy(100 + 100 * _extent);
    expect(column.built, contains(100));
    expect(column.built, isNot(contains(0)));
    expect(column.item(100).text, 'Рядок 101');
    expect(column.item(100).rect.top, moreOrLessEquals(0, epsilon: 0.5));
  });

  testWidgets('a kept item is built far from the view at its own height; '
      'the items after it stand under that height', (tester) async {
    final screen = await pumpComponent(tester, _inScroll(500, keep: {300}));
    final column = screen.first(LazyColumnHarness.kind);
    expect(column.built, contains(300));
    expect(column.item(300).size.height, 200);
    await column.pump(); // the height measured after the layout
    expect(column.size.height, 499 * _extent + 200);
    expect(column.topOf(301), 300 * _extent + 200);

    await column.scrollBy(100 + 301 * _extent + 160);
    expect(column.built, contains(301));
    expect(column.item(301).rect.top, moreOrLessEquals(0, epsilon: 0.5));
  });

  testWidgets('without a scroll above it every item is built', (tester) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 300,
        child: LazyColumn(
          itemCount: 10,
          itemExtent: _extent,
          itemBuilder: _item,
        ),
      ),
    );
    final column = screen.first(LazyColumnHarness.kind);
    expect(column.built, hasLength(10));
    expect(column.item(9).exists, isTrue);
  });
}
