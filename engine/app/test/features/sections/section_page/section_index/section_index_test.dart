// Checks the «Усе в розділі» index of a section's workplace: one stop of Tab,
// columns of even height, groups that start unfolded where the index is the
// whole page.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/features/sections/section_page/section_index/section_index.dart';

import '../../../../core/ui/ds/gallery_harness.dart';
import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import '../section_page_harness.dart';

/// A section with groups of [sizes] entries.
SectionInfo _section(List<int> sizes) => SectionInfo(
  code: 'admin',
  label: 'Адміністрування',
  order: 1,
  groups: [
    for (final (g, n) in sizes.indexed)
      SectionGroup(
        code: 'g$g',
        label: 'Група $g',
        items: [
          for (var i = 0; i < n; i++)
            SectionItem(
              kind: MenuItemKind.processor,
              code: '$g.$i',
              label: 'Пункт $g.$i',
            ),
        ],
      ),
  ],
);

Future<SectionIndexHarness> _pump(
  WidgetTester tester,
  List<int> sizes, {
  int columns = 1,
  bool accordion = false,
  bool unfolded = false,
}) async {
  tester.view
    ..physicalSize = const Size(1440, 1200)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final screen = await pumpComponent(
    tester,
    SizedBox(
      width: 1200,
      child: SectionIndex(
        section: _section(sizes),
        favourites: const [],
        onOpen: (_) {},
        onCreate: (_) {},
        onStar: (_) {},
        columns: columns,
        accordion: accordion,
        unfolded: unfolded,
      ),
    ),
  );
  return screen.first(SectionIndexHarness.kind);
}

/// How many entries each column of [index] holds, left to right.
List<int> _columnsOf(SectionIndexHarness index, List<int> sizes) {
  final counts = <double, int>{};
  for (final (g, n) in sizes.indexed) {
    for (var i = 0; i < n; i++) {
      final left = index.item('processor', '$g.$i').rect.left;
      counts[left] = (counts[left] ?? 0) + 1;
    }
  }
  return [for (final x in counts.keys.toList()..sort()) counts[x]!];
}

void main() {
  testWidgets('the columns are as short as the entries allow, in the order of '
      'the menu', (tester) async {
    // «Адміністрування»: a report and thirteen processors.
    var index = await _pump(tester, const [1, 13], columns: 4);
    expect(_columnsOf(index, const [1, 13]), [1, 3, 5, 5]);
    // A long list alone («Довідники») takes every column evenly.
    index = await _pump(tester, const [46], columns: 4);
    final long = _columnsOf(index, const [46]);
    expect(long, hasLength(4));
    expect(long.reduce((a, b) => a + b), 46);
    for (final n in long) {
      expect(n, inInclusiveRange(10, 12));
    }
    // Fewer entries than the columns hold: the titles stay with them.
    index = await _pump(tester, const [2, 2], columns: 4);
    expect(_columnsOf(index, const [2, 2]), [2, 2]);
  });

  testWidgets('a phone: the groups start folded, or unfolded where the index '
      'is the whole page; a tap changes one', (tester) async {
    var index = await _pump(tester, const [3, 2], accordion: true);
    expect(index.openGroups, isEmpty);
    index = await _pump(tester, const [3, 2], accordion: true, unfolded: true);
    expect(index.openGroups, ['g0', 'g1']);
    await index.groupToggle('g0').tap();
    expect(index.openGroups, ['g1']);
  });

  testWidgets('↑ ↓ go through the entries of every group in a row; the index '
      'is one stop of Tab; Enter opens; «+» creates', (tester) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final section = app.harness(SectionPageHarness.kind);
    final index = await section.openIndex();
    await index.item('document', 'trade.debt_offset').focus();
    await app.screen.keys.arrowDown();
    expect(index.focusedItem, 'section-item-catalog-counterparty');
    await app.screen.keys.arrowUp();
    expect(index.focusedItem, 'section-item-document-trade.debt_offset');
    await app.screen.keys.arrowDown();
    await app.screen.keys.tab();
    // The open list lies over the page, so the keyboard stays in it; Tab stops
    // at it once and does not walk its entries.
    expect(index.focusedItem, 'section-item-catalog-counterparty');
    await app.screen.keys.shiftTab();
    expect(index.focusedItem, 'section-item-catalog-counterparty');
    await app.screen.keys.enter();
    expect(app.location, '/catalogs/counterparty');
    app.router.pop();
    await app.screen.settle();
    await section.openIndex();
    await index.create('trade.customer_invoice').tap();
    expect(app.location, '/documents/new/trade.customer_invoice');
  });
}
