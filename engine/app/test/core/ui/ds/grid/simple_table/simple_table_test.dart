// `SimpleTable` and `SimpleCell`: a small static table; the cells of a
// numeric column are right aligned, a selectable table lets the text be
// copied.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _columns = [SimpleColumn('Рядок'), SimpleColumn('Сума', numeric: true)];
const _rows = [
  [SimpleCell('Дохід'), SimpleCell('100,00')],
  [SimpleCell('Витрати', indent: 1), SimpleCell('40,00')],
];

void main() {
  testWidgets('columns, rows and cells; numbers on the right', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 400,
        child: SimpleTable(columns: _columns, rows: _rows),
      ),
    );
    final table = screen.first(SimpleTableHarness.kind);
    expect(table.columns, ['Рядок', 'Сума']);
    expect(table.rowCount, 2);
    expect(table.cell(1, 'Сума'), '40,00');
    expect(table.rowTexts(0), ['Дохід', '100,00']);

    final cells = table.all(SimpleCellHarness.kind);
    final byText = {for (final c in cells) c.text: c};
    expect(byText['100,00']!.textAlign, TextAlign.right);
    expect(byText['Дохід']!.textAlign, TextAlign.left);
    expect(byText['Витрати']!.indent, 1);
    expect(byText['Дохід']!.isSelectable, isFalse);
  });

  testWidgets('a selectable table shows selectable cells', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 400,
        child: SimpleTable(columns: _columns, rows: _rows, selectable: true),
      ),
    );
    final cells = {
      for (final c in screen.all(SimpleCellHarness.kind)) c.text: c,
    };
    for (final text in ['Дохід', '100,00', 'Витрати', '40,00']) {
      expect(cells[text]!.isSelectable, isTrue, reason: text);
    }
  });

  // A selectable cell was a read-only text field in the semantics tree,
  // and the browser shows such a field empty: the values of a tax form
  // read '' by their addresses `grid:regforms.values/<r>/value`.
  testWidgets('a selectable cell says its text by its address, as a plain '
      'one does', (tester) async {
    const columns = [
      SimpleColumn('Рядок', id: 'line'),
      SimpleColumn('Сума', numeric: true, id: 'amount'),
    ];
    for (final selectable in [false, true]) {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 400,
          child: SimpleTable(
            columns: columns,
            rows: _rows,
            selectable: selectable,
            semanticsId: 'values',
          ),
        ),
      );
      final table = screen.first(SimpleTableHarness.kind);
      expect(
        [
          for (var r = 0; r < 2; r++)
            for (final id in ['line', 'amount']) table.spokenById(r, id),
        ],
        ['Дохід', '100,00', 'Витрати', '40,00'],
        reason: 'selectable: $selectable',
      );
    }
  });

  testWidgets('a long value wraps: the flexible column keeps its width', (
    tester,
  ) async {
    // The values of a tax form: «Показник» is flexible and the value column is
    // sized by its content, so one long value must not take the whole width and
    // squeeze every indicator name to one letter per line.
    final long = List.filled(40, 'Довга текстова відповідь').join(' ');
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 800,
        child: SimpleTable(
          selectable: true,
          columns: const [
            SimpleColumn('Рядок', width: IntrinsicColumnWidth()),
            SimpleColumn('Показник'),
            SimpleColumn(
              'Значення',
              width: IntrinsicColumnWidth(),
              numeric: true,
            ),
          ],
          rows: [
            const [
              SimpleCell('1'),
              SimpleCell('Операції на митній території України'),
              SimpleCell('20025'),
            ],
            [
              const SimpleCell('2'),
              const SimpleCell('Пояснення'),
              SimpleCell(long),
            ],
          ],
        ),
      ),
    );
    final table = screen.first(SimpleTableHarness.kind);
    expect(table.width, 800);
    expect(table.columnWidth('Значення'), lessThanOrEqualTo(800 * 0.3 + 0.5));
    expect(table.columnWidth('Показник'), greaterThan(800 * 0.3));
    // A short content column keeps its own width.
    expect(table.columnWidth('Рядок'), lessThan(100));
  });

  testWidgets('without a flexible column the content decides alone', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: SimpleTable(
          columns: [
            SimpleColumn('№', width: IntrinsicColumnWidth()),
            SimpleColumn('Сума', width: IntrinsicColumnWidth()),
          ],
          rows: [
            [SimpleCell('1'), SimpleCell('1 000 000,00')],
          ],
        ),
      ),
    );
    final table = screen.first(SimpleTableHarness.kind);
    expect(table.columnWidth('Сума'), greaterThan(40));
  });
}
