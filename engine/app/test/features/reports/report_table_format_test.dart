import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../harness_core/harness.dart';

final _result = ReportResult.fromJson({
  'title': 'Конструктор',
  'columns': [
    {'key': 'row', 'label': 'Рахунок', 'type': 'string'},
    {'key': 'm1', 'label': 'Оборот Дт', 'type': 'amount'},
    {'key': 'm2', 'label': 'Оборот Кт', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {'row': '361', 'm1': '-100.00', 'm2': '50.00'},
      'cellFormats': {'m1': 'NEGATIVE'},
    },
    {
      'cells': {'row': '631', 'm1': '10.00', 'm2': '20.00'},
      'format': 'HIGHLIGHT',
    },
  ],
});

Future<ReportTableHarness> _pump(WidgetTester tester, ThemeData theme) async {
  tester.view.physicalSize = const Size(1000, 400);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: theme,
      home: Scaffold(
        body: ReportTable(
          result: _result,
          collapsed: const {},
          onToggle: (_) {},
          onDrill: (_) {},
          autofocus: false,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(ReportTableHarness.kind);
}

void main() {
  // Every theme of the client.
  for (final (name, theme) in [
    for (final v in AppThemeVariant.values) (v.name, AppTheme.of(v)),
  ]) {
    testWidgets('cellFormats.negative is red text in the $name theme', (
      tester,
    ) async {
      final table = await _pump(tester, theme);
      final scheme = theme.colorScheme;
      final negative = table.cellText('0', 'm1');
      expect(negative.text, '-100,00');
      expect(negative.color, scheme.toneColor(StatusTone.error));
      // The other cell of the row is not formatted.
      final other = table.cellText('0', 'm2');
      expect(other.text, '50,00');
      expect(other.color, isNot(scheme.toneColor(StatusTone.error)));
      // A highlighted row has the warning container behind every cell.
      expect(
        table.cellBackground('1', 'm2'),
        scheme.toneContainer(StatusTone.warning),
      );
      final highlighted = table.cellText('1', 'm2');
      expect(highlighted.text, '20,00');
      expect(highlighted.color, scheme.onToneContainer(StatusTone.warning));
    });
  }
}
