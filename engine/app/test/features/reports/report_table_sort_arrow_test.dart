import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/grid_sort.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../harness_core/harness.dart';

/// ОСВ in miniature: right-aligned amount columns (140 px for the long
/// sums) with two-line labels.
ReportResult _osv({String closeLabel = 'Сальдо на кінець, Дт'}) =>
    ReportResult.fromJson({
      'title': 'Оборотно-сальдова відомість',
      'columns': [
        {'key': 'account', 'label': 'Рахунок', 'type': 'string'},
        {'key': 'turnCr', 'label': 'Обороти, Кт', 'type': 'amount'},
        {'key': 'closeDr', 'label': closeLabel, 'type': 'amount'},
        {'key': 'name', 'label': 'Найменування рахунку', 'type': 'string'},
      ],
      'rows': [
        {
          'cells': {
            'account': '281',
            'turnCr': '1234567890.00',
            'closeDr': '1234567890.00',
            'name': 'Товари на складі',
          },
        },
      ],
    });

Future<ReportTableHarness> _pump(
  WidgetTester tester,
  ReportResult result,
  GridSort sort,
) async {
  tester.view.physicalSize = const Size(1200, 600);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      // The test font draws every glyph as a square; at half the size the
      // label has the proportions of the real font in the 140 px column.
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context)
            .copyWith(textScaler: const TextScaler.linear(0.5)),
        child: child!,
      ),
      home: Scaffold(
        body: ReportTable(
          result: result,
          collapsed: const {},
          onToggle: (_) {},
          onDrill: (_) {},
          sort: sort,
          onSortChanged: (_) {},
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(ReportTableHarness.kind);
}

void main() {
  // For «Сальдо на кінець, Дт» the ↓ was drawn at the left edge
  // of the header cell, next to «Обороти, Кт».
  testWidgets('the arrow of a right-aligned two-line label trails its last '
      'line at the right edge', (tester) async {
    final table = await _pump(
      tester,
      _osv(),
      const GridSort('closeDr', ascending: false),
    );
    final cell = table.header('closeDr').rect;
    final arrowHarness = table.sortArrow('closeDr');
    expect(arrowHarness, isShown);
    final arrow = arrowHarness.rect;
    expect(table.sortArrowIcon('closeDr'), DsIcons.arrowDown);
    // The arrow is inside its own cell, at the right (after «Дт»), far from the
    // neighbouring «Обороти, Кт».
    expect(arrow.left, greaterThan(cell.center.dx));
    expect(arrow.right, lessThanOrEqualTo(cell.right - 8 + 0.5));
    // The label wraps to two lines and the arrow is on the second one.
    final label = table.headerParagraph('closeDr').rect;
    expect(label.height, greaterThan(arrow.height * 1.5), reason: 'two lines');
    expect(arrow.center.dy, greaterThan(label.center.dy));
    expect(arrow.bottom, lessThanOrEqualTo(label.bottom + 0.5));
  });

  testWidgets('a left-aligned label keeps its arrow right after the text', (
    tester,
  ) async {
    final table = await _pump(tester, _osv(), const GridSort('account'));
    final cell = table.header('account').rect;
    expect(table.sortArrowIcon('account'), DsIcons.arrowUp);
    final arrow = table.sortArrow('account').rect;
    expect(arrow.left, greaterThan(cell.left + 8));
    expect(arrow.right, lessThan(cell.right));
  });

  testWidgets('a label cut with «…» still shows its arrow in the cell', (
    tester,
  ) async {
    final table = await _pump(
      tester,
      _osv(
        closeLabel:
            'Сальдо на кінець періоду за дебетом рахунку з урахуванням '
            'усіх субрахунків',
      ),
      const GridSort('closeDr'),
    );
    final cell = table.header('closeDr').rect;
    final arrowHarness = table.sortArrow('closeDr');
    expect(arrowHarness, isShown);
    final arrow = arrowHarness.rect;
    expect(arrow.left, greaterThan(cell.center.dx));
    expect(arrow.right, lessThanOrEqualTo(cell.right - 8 + 0.5));
    expect(tester.takeException(), isNull);
  });

  // The sort key number to the right of the arrow of a two-line label must not
  // reach beyond the paragraph and be cut at its right edge.
  testWidgets('the number of a key by a two-line label is whole', (
    tester,
  ) async {
    final table = await _pump(
      tester,
      _osv(),
      const GridSort(
        'closeDr',
        ascending: false,
        then: [GridSortKey('account')],
      ),
    );
    expect(table.sortRank('closeDr'), 1);
    expect(table.sortRank('account'), 2);
    final cell = table.header('closeDr').rect;
    final rank = table.sortArrow('closeDr').rankRect!;
    expect(rank.right, lessThanOrEqualTo(cell.right));
    expect(rank.left, greaterThan(table.sortArrow('closeDr').rect.center.dx));
    expect(table.headerClipsOverflow('closeDr'), isFalse);
  });
}
