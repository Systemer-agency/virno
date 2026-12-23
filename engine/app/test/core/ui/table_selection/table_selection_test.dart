import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/table_selection/table_selection.dart';

import '../../../harness_core/harness.dart';
import 'table_selection_harness.dart';

void main() {
  group('the text of a cell for a spreadsheet', () {
    test('numbers: no separators of thousands, a decimal comma', () {
      expect(copyCellText('1 234,50', kind: CopyKind.number), '1234,50');
      expect(copyCellText('1 234 567,5', kind: CopyKind.number), '1234567,5');
      expect(copyCellText('20000.00', kind: CopyKind.number), '20000,00');
      expect(copyCellText('-12.5', kind: CopyKind.number), '-12,5');
      expect(copyCellText('7', kind: CopyKind.number), '7');
      // Not a number: as shown.
      expect(copyCellText('—', kind: CopyKind.number), '—');
      expect(copyCellText('3 шт.', kind: CopyKind.number), '3 шт.');
      expect(copyCellText('', kind: CopyKind.number), '');
    });

    test('dates: дд.мм.рррр', () {
      expect(copyCellText('2026-03-15', kind: CopyKind.date), '15.03.2026');
      expect(
        copyCellText('2026-03-15T10:42:00', kind: CopyKind.date),
        '15.03.2026',
      );
      expect(copyCellText('15.03.2026', kind: CopyKind.date), '15.03.2026');
    });

    test('a text (a reference by its name) stays as shown', () {
      expect(copyCellText('ТОВ «Альфа»'), 'ТОВ «Альфа»');
      expect(copyCellText('1 234,50'), '1 234,50');
    });
  });

  group('TSV', () {
    test('tabs between the cells, a line per row, headers first', () {
      final data = [
        ['Товар', 'Кількість', 'Сума'],
        ['Папір А4', '2', '300,00'],
        ['Ручка', '10', '55,50'],
      ];
      final tsv = tableTsv(
        rows: [1, 2],
        columns: [0, 2],
        cell: (r, c) => data[r][c],
        header: (c) => data[0][c],
      );
      expect(tsv, 'Товар\tСума\nПапір А4\t300,00\nРучка\t55,50');
    });

    test('a tab, a line break or a quote in a text is quoted', () {
      final tsv = tableTsv(
        rows: [0],
        columns: [0, 1, 2],
        cell: (_, c) => ['ТОВ "Бета"', 'рядок 1\nрядок 2', 'a\tb'][c],
      );
      expect(tsv, '"ТОВ ""Бета"""\t"рядок 1\nрядок 2"\t"a\tb"');
    });

    test('a text that would run as a formula stays a text', () {
      String copied(String text) =>
          tableTsv(rows: const [0], columns: const [0], cell: (r, c) => text);
      for (final formula in [
        '=1+1',
        ' =1+1',
        '@SUM(A1)',
        '+SUM(A1)',
        "-cmd|' /C calc'!A0",
      ]) {
        expect(copied(formula), "'$formula");
      }
      for (final text in [
        '-1 200,50',
        '+380 (44) 123-45-67',
        '- без договору',
        'а = б',
        '',
      ]) {
        expect(copied(text), text);
      }
    });

    test('a footer line closes it', () {
      final tsv = tableTsv(
        rows: [0],
        columns: [0, 1],
        cell: (_, c) => ['361', '100,00'][c],
        footer: ['Разом', '100,00'],
      );
      expect(tsv, '361\t100,00\nРазом\t100,00');
    });

    test('the message says how much was copied', () {
      expect(copiedMessage(1, 1), 'Скопійовано значення');
      expect(copiedMessage(3, 4), 'Скопійовано: 3 рядки × 4 колонки');
      expect(copiedMessage(1, 5), 'Скопійовано: 1 рядок × 5 колонок');
      expect(copiedMessage(21, 1), 'Скопійовано: 21 рядок × 1 колонка');
      // Whole rows (a row, the table, «№», Ctrl+A): the rows alone.
      expect(copiedMessage(1, 5, wholeRows: true), 'Скопійовано 1 рядок');
      expect(copiedMessage(3, 4, wholeRows: true), 'Скопійовано 3 рядки');
      expect(copiedMessage(2, 4, wholeRows: true), 'Скопійовано 2 рядки');
      expect(copiedMessage(5, 4, wholeRows: true), 'Скопійовано 5 рядків');
      expect(copiedMessage(11, 4, wholeRows: true), 'Скопійовано 11 рядків');
      expect(copiedMessage(21, 4, wholeRows: true), 'Скопійовано 21 рядок');
      expect(copiedMessage(47, 6, wholeRows: true), 'Скопійовано 47 рядків');
    });
  });

  group('the model of the selection', () {
    test('Shift+arrows: from the cursor, the extent moves', () {
      final m = TableSelectionModel();
      expect(
        m.rangeOr((row: 2, col: 1), 10, 4),
        TableRange.cell((row: 2, col: 1)),
      );
      m.extend((row: 2, col: 1), (row: 3, col: 1));
      m.extend((row: 2, col: 1), (row: 3, col: 3));
      expect(
        m.rangeOr((row: 2, col: 1), 10, 4),
        const TableRange(top: 2, left: 1, bottom: 3, right: 3),
      );
      expect(m.contains(3, 2, 4), isTrue);
      expect(m.contains(1, 2, 4), isFalse);
      // Back to the anchor: no range, the cursor cell again.
      m.extend((row: 2, col: 1), (row: 2, col: 1));
      expect(m.hasRange, isFalse);
    });

    test('a range upwards and leftwards is the same rectangle', () {
      final m = TableSelectionModel()
        ..extend((row: 5, col: 3), (row: 1, col: 0));
      expect(
        m.rangeOr((row: 5, col: 3), 10, 4),
        const TableRange(top: 1, left: 0, bottom: 5, right: 3),
      );
    });

    test('a drag: the rectangle from the press; a plain move clears it', () {
      final m = TableSelectionModel()..startDrag((row: 1, col: 1));
      expect(m.dragging, isTrue);
      expect(m.dragTo((row: 4, col: 2)), isTrue);
      expect(
        m.value!.range(5),
        const TableRange(top: 1, left: 1, bottom: 4, right: 2),
      );
      m.endDrag();
      expect(m.dragTo((row: 0, col: 0)), isFalse);
      expect(m.clear(), isTrue);
      expect(m.value, isNull);
    });

    test('«№» selects rows whole; with Shift — from the anchor', () {
      final m = TableSelectionModel()..rows(2);
      expect(
        m.rangeOr((row: 0, col: 0), 10, 4),
        const TableRange(top: 2, left: 0, bottom: 2, right: 3),
      );
      m.rows(5, extend: true);
      expect(
        m.rangeOr((row: 0, col: 0), 10, 4),
        const TableRange(top: 2, left: 0, bottom: 5, right: 3),
      );
      // Shift+arrows keep the rows whole
      m.extend((row: 2, col: 0), (row: 6, col: 1));
      expect(m.value!.wholeRows, isTrue);
      expect(
        m.rangeOr((row: 0, col: 0), 10, 4).toString(),
        const TableRange(top: 2, left: 0, bottom: 6, right: 3).toString(),
      );
    });

    test('Ctrl+A: every row; a range past fewer rows is clamped', () {
      final m = TableSelectionModel()..all(8);
      expect(
        m.rangeOr((row: 3, col: 1), 8, 3),
        const TableRange(top: 0, left: 0, bottom: 7, right: 2),
      );
      expect(
        m.rangeOr((row: 3, col: 1), 4, 3),
        const TableRange(top: 0, left: 0, bottom: 3, right: 2),
      );
      expect(m.rangeOr((row: 3, col: 1), 0, 3), isNull);
    });
  });

  group('the rows under the selection', () {
    void draw(TableSelectionModel m, String rows, {String columns = 'abc'}) =>
        m.draw(
          rowCount: rows.length,
          rowAt: (r) => rows[r],
          columns: columns.split(''),
        );

    /// The rows 1–2 of «12345» selected.
    TableSelectionModel selected() {
      final m = TableSelectionModel();
      draw(m, '12345');
      return m..extend((row: 1, col: 0), (row: 2, col: 1));
    }

    test('stay: the selection stays, whatever comes around them', () {
      for (final rows in ['12345', '123456', '923', '1239']) {
        final m = selected();
        draw(m, rows);
        expect(m.hasRange, isTrue, reason: rows);
      }
    });

    test('change: the selection goes, however many rows came', () {
      for (final rows in ['67890', '13245', '1', '', '112345']) {
        final m = selected();
        draw(m, rows);
        expect(m.value, isNull, reason: rows);
      }
      final m = selected();
      draw(m, '12345', columns: 'bac');
      expect(m.value, isNull, reason: 'other columns');
    });

    test('Ctrl+A goes when the table grows; a drag over other rows '
        'ends', () {
      final m = TableSelectionModel();
      draw(m, '123');
      m.all(3);
      draw(m, '123');
      expect(m.hasRange, isTrue);
      draw(m, '1234');
      expect(m.value, isNull);
      m.startDrag((row: 1, col: 0));
      draw(m, '1234');
      expect(m.dragging, isTrue);
      draw(m, '4321');
      expect(m.dragging, isFalse);
    });
  });

  group('TableRangeMark', () {
    Future<List<TableRangeMarkHarness>> pump(
      WidgetTester tester, {
      required bool selected,
      bool focused = true,
    }) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          home: Scaffold(
            body: Row(
              children: [
                TableRangeMark(
                  selected: selected,
                  focused: focused,
                  child: const SizedBox(
                    width: 80,
                    height: 28,
                    child: Text('1'),
                  ),
                ),
              ],
            ),
          ),
        ),
      );
      return rangeMarksOf(ScreenHarness(tester));
    }

    testWidgets('a selected cell has the see-through fill of the theme; '
        'paler without the keyboard', (tester) async {
      final grid = GridStyle(AppTheme.of().colorScheme);
      final on = await pump(tester, selected: true);
      expect(on.single.isSelected, isTrue);
      expect(on.single.fill, grid.rangeColor(focused: true));
      final pale = await pump(tester, selected: true, focused: false);
      expect(pale.single.fill, grid.rangeColor(focused: false));
      final off = await pump(tester, selected: false);
      expect(off.single.isSelected, isFalse);
      expect(off.single.fill, isNull);
    });
  });
}
