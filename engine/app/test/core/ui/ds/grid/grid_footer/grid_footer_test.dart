// `GridFooter`: the totals line under the rows of a table, either free
// children or a row of cells.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('a table shows its footer under the rows', (tester) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 400,
        height: 200,
        child: DenseTable<String>(
          columns: [GridColumn(id: 'name', label: 'Назва', value: (r) => r)],
          rows: const ['Альфа', 'Бета'],
          footer: const GridFooter(children: [Text('Разом: 2')]),
        ),
      ),
    );
    final table = screen.first(DenseTableHarness.kind);
    final footer = table.footer;
    expect(footer.text, 'Разом: 2');
    expect(footer.rect.top, greaterThanOrEqualTo(table.row(1).rect.bottom));
  });

  testWidgets('the cells variant lays out its own row', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 400,
        child: GridFooter.cells(
          child: Row(children: [Text('Разом'), Spacer(), Text('1 000,00')]),
        ),
      ),
    );
    expect(screen.first(GridFooterHarness.kind).texts, ['Разом', '1 000,00']);
  });
}
