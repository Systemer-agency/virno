// Tests `DsTraceTable`, the table of a calculation trace (the breakdown of a
// closing step, the months of an average), with its header, its rows, the
// totals line and the note on a table the server truncated. A table longer than
// `DsTrace.tableMaxRows` rows scrolls down inside its box and is a focus stop;
// a short one is not.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/trace.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

TraceTable _months(int n, {bool truncated = false, int? rowCount}) =>
    TraceTable(
      code: 'months',
      label: 'Місяці розрахункового періоду',
      columns: const [
        TraceColumn(key: 'month', label: 'Місяць', unit: TraceUnit.period),
        TraceColumn(key: 'days', label: 'Дні', unit: TraceUnit.days),
        TraceColumn(key: 'income', label: 'Заробіток', unit: TraceUnit.money),
      ],
      rows: [
        for (var i = 1; i <= n; i++)
          ['2025-${i.toString().padLeft(2, '0')}', '21', '10000.00'],
      ],
      totals: {'income': '${n * 10000}.00'},
      truncated: truncated,
      rowCount: rowCount,
    );

Future<DsTraceTableHarness> _pump(WidgetTester tester, TraceTable t) async {
  final screen = await pumpComponent(
    tester,
    SizedBox(
      width: 600,
      child: DsTraceTable(table: t, gridId: 'grid:explanation.${t.code}'),
    ),
  );
  return screen.first(DsTraceTableHarness.kind);
}

void main() {
  testWidgets('the header, the rows in the units of their columns and the '
      'totals line', (tester) async {
    final table = await _pump(tester, _months(3));
    expect(table.id, 'grid:explanation.months');
    expect(table.columns, containsAll(['Місяць', 'Дні', 'Заробіток']));
    expect(table.rows, hasLength(3));
    expect(table.row(0), ['01.2025', '21', '10 000,00']);
    expect(table.totals, contains('30 000,00'));
    // Three rows fit, so nothing scrolls and Tab skips the table.
    expect(table.scrollsDown, isFalse);
    expect(table.isFocusStop, isFalse);
  });

  testWidgets('a table longer than its box scrolls down inside it and '
      'takes the focus', (tester) async {
    final table = await _pump(tester, _months(DsTrace.tableMaxRows + 3));
    expect(table.scrollsDown, isTrue);
    expect(table.isFocusStop, isTrue);
    expect(table.downOffset, 0);
  });
}
