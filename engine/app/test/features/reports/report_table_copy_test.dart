import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/table_selection/table_selection.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../core/ui/table_selection/table_selection_harness.dart';
import '../../harness_core/harness.dart';

const _columns = [
  ReportColumn(key: 'account', label: 'Рахунок', type: FieldKind.account),
  ReportColumn(key: 'date', label: 'Дата', type: FieldKind.date),
  ReportColumn(
    key: 'dr',
    label: 'Дт',
    type: FieldKind.amount,
    group: 'Обороти',
  ),
  ReportColumn(
    key: 'cr',
    label: 'Кт',
    type: FieldKind.amount,
    group: 'Обороти',
  ),
];

final _result = ReportResult(
  title: 'Оборотно-сальдова відомість',
  subtitle: '',
  columns: _columns,
  rows: const [
    ReportRow(
      cells: {
        'account': '281',
        'date': '2026-03-15',
        'dr': '1234.50',
        'cr': '20000.00',
      },
    ),
    ReportRow(
      cells: {'account': '361', 'date': '2026-03-16', 'dr': '7', 'cr': ''},
    ),
    ReportRow(
      cells: {'account': '631', 'date': '2026-03-17', 'dr': '', 'cr': '15.5'},
    ),
  ],
  totals: const {'dr': '1241.50', 'cr': '20015.50'},
);

void main() {
  group('copying a report as in a spreadsheet', () {
    testWidgets('Ctrl+C copies the cell under the cursor: a number with a '
        'decimal comma, a date дд.мм.рррр', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(tester, _result);
      final keys = ScreenHarness(tester).keys;
      await table.focus();
      await keys.arrowRight();
      await keys.copyCells();
      expect(clipboard.last, '15.03.2026');
      await keys.arrowRight();
      await keys.copyCellsIns();
      expect(clipboard.last, '1234,50');
    });

    testWidgets('Shift+arrows select a range; Ctrl+Shift+C copies it with '
        'the headers of the columns as one line', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(tester, _result);
      final keys = ScreenHarness(tester).keys;
      await table.focus();
      await keys.arrowRight();
      await keys.arrowRight();
      await keys.shift(LogicalKeyboardKey.arrowRight);
      await keys.shift(LogicalKeyboardKey.arrowDown);
      expect(table.isInRange(1, 'cr'), isTrue);
      expect(table.isInRange(2, 'cr'), isFalse);
      await keys.copyWithHeaders();
      expect(clipboard.cells, [
        ['Обороти / Дт', 'Обороти / Кт'],
        ['1234,50', '20000,00'],
        ['7', ''],
      ]);
      await keys.arrowUp();
      expect(table.isInRange(1, 'cr'), isFalse);
    });

    // The page changes one set of the folded groups in place: the table
    // compared the set with itself and kept a range of other rows.
    testWidgets('a group folded above the range: the range is gone', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(
        tester,
        ReportResult(
          title: 'Обороти',
          subtitle: '',
          columns: _columns,
          rows: [
            ReportRow(
              cells: const {'account': '28', 'dr': '9'},
              children: _result.rows,
            ),
            for (final a in ['37', '66', '70', '90'])
              ReportRow(cells: {'account': a, 'dr': '1'}),
          ],
        ),
      );
      final keys = ScreenHarness(tester).keys;
      await table.cell(1, 'account').click();
      await keys.shift(LogicalKeyboardKey.arrowDown);
      expect(table.isInRange(2, 'account'), isTrue);
      await table.toggle('0');
      expect(table.rowPaths, ['0', '1', '2', '3', '4']);
      expect(table.isInRange(2, 'account'), isFalse);
      await keys.copyCells();
      expect(clipboard.cells, hasLength(1));
    });

    testWidgets('Ctrl+A copies every row and the line «Разом»', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(tester, _result);
      await table.focus();
      await ScreenHarness(tester).keys.selectAll();
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.cells, [
        ['281', '15.03.2026', '1234,50', '20000,00'],
        ['361', '16.03.2026', '7', ''],
        ['631', '17.03.2026', '', '15,5'],
        ['Разом', '', '1241,50', '20015,50'],
      ]);
      expect(ScreenHarness(tester).snack.message, 'Скопійовано 3 рядки');
    });

    testWidgets('the mouse: Shift+click extends the range without a drill; '
        'a drag selects the cells', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(tester, _result);
      await table.cell(0, 'account').click();
      await table.cell(2, 'date').shiftClick();
      expect(table.isInRange(1, 'date'), isTrue);
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.cells, [
        ['281', '15.03.2026'],
        ['361', '16.03.2026'],
        ['631', '17.03.2026'],
      ]);
      await table.cell(1, 'dr').dragWithMouseTo(table.cell(2, 'cr'));
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.cells, [
        ['7', ''],
        ['', '15,5'],
      ]);
    });

    testWidgets('the right button: the menu of a cell at the press, alone '
        'or of the page', (tester) async {
      final alone = await pumpReportTable(tester, _result);
      final menu = MenuHarness(tester);
      late bool atPress;
      await alone
          .cell(2, 'account')
          .rightPress(() async => atPress = menu.isOpen);
      expect(atPress, isTrue);
      await alone.press(LogicalKeyboardKey.escape);
      expect(menu.isOpen, isFalse);

      final menus = <ReportCellRef>[];
      final paged = await pumpReportTable(
        tester,
        _result,
        onCellMenu: menus.add,
      );
      late int atPagePress;
      await paged
          .cell(1, 'dr')
          .rightPress(() async => atPagePress = menus.length);
      expect(atPagePress, 1);
      expect(menus, hasLength(1), reason: 'the release opens no second one');
    });

    testWidgets('the menu of a cell gives the copying to the page; without '
        'a page menu the table shows it', (tester) async {
      final clipboard = CopiedText(tester);
      final menus = <ReportCellRef>[];
      final table = await pumpReportTable(
        tester,
        _result,
        onCellMenu: menus.add,
      );
      await table.cell(1, 'dr').rightClick();
      menus.single.copy.copyRow();
      await tester.pumpAndSettle();
      expect(clipboard.cells, [
        ['361', '16.03.2026', '7', ''],
      ]);

      final alone = await pumpReportTable(tester, _result);
      await alone.cell(2, 'account').rightClick();
      final menu = MenuHarness(tester);
      expect(menu.labels, [
        'Копіювати в буфер Ctrl+C', // the keys under the label
        'Копіювати з заголовками Ctrl+Shift+C',
        'Копіювати рядок',
        'Копіювати таблицю Ctrl+A, Ctrl+Shift+C',
      ]);
      await menu.choose(const Key(TableCopyIds.copy));
      expect(clipboard.last, '631');
    });

    testWidgets('a sorted report is copied in the order of the screen', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(tester, _result, sorting: true);
      await table.sortBy('Кт');
      await table.sortBy('Кт'); // ↓, the empty last
      await table.focus();
      await ScreenHarness(tester).keys.home();
      await ScreenHarness(tester).keys.shift(LogicalKeyboardKey.end);
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.cells, [
        ['281'],
        ['631'],
        ['361'],
      ]);
    });

    // A click on a header must leave the keyboard in the table; otherwise
    // Ctrl+A / Ctrl+C do nothing until a click on a cell.
    testWidgets('a click on a header leaves the keyboard in the table: '
        'Ctrl+A and Ctrl+C copy the sorted report at once', (tester) async {
      final clipboard = CopiedText(tester);
      // The keyboard is elsewhere: on «Сформувати», in a parameter.
      final table = await pumpReportTable(
        tester,
        _result,
        sorting: true,
        autofocus: false,
      );
      expect(table.hasFocus, isFalse);
      await table.sortBy('Кт');
      await table.sortBy('Кт'); // ↓, the empty last
      expect(table.hasFocus, isTrue);
      await ScreenHarness(tester).keys.selectAll();
      await ScreenHarness(tester).keys.copyCells();
      expect(
        [for (final row in clipboard.cells) row.first],
        ['281', '631', '361', 'Разом'],
      );
    });

    // In a browser with the semantics on (the driver), a click on a header
    // arrives as the «tap» of its node, without the pointer. The keyboard must
    // still move to the table; otherwise it stays where it was and Ctrl+A /
    // Ctrl+C do nothing.
    testWidgets('a click on a header in a browser with the semantics on '
        'leaves the keyboard in the table: Ctrl+A and Ctrl+C copy', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(
        tester,
        _result,
        sorting: true,
        autofocus: false,
      );
      await table.header('Кт').pageTap();
      expect(table.sort, isNotNull);
      expect(table.hasFocus, isTrue);
      await ScreenHarness(tester).keys.selectAll();
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.cells, hasLength(4));
      semantics.dispose();
    });

    testWidgets('a click on the header of a report that does not sort '
        'leaves the keyboard in the table too', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(tester, _result, autofocus: false);
      await table.header('Рахунок').tap();
      expect(table.hasFocus, isTrue);
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.last, '281');
    });

    testWidgets('«Копіювати таблицю»: the rows of the screen with the '
        'headers and «Разом», from the menu of any cell', (tester) async {
      final clipboard = CopiedText(tester);
      const table = [
        ['Рахунок', 'Дата', 'Обороти / Дт', 'Обороти / Кт'],
        ['281', '15.03.2026', '1234,50', '20000,00'],
        ['361', '16.03.2026', '7', ''],
        ['631', '17.03.2026', '', '15,5'],
        ['Разом', '', '1241,50', '20015,50'],
      ];
      final alone = await pumpReportTable(tester, _result);
      await alone.cell(1, 'dr').rightClick();
      await MenuHarness(tester).choose(const Key(TableCopyIds.copyTable));
      expect(clipboard.cells, table);
      expect(ScreenHarness(tester).snack.message, 'Скопійовано 3 рядки');

      // The page's menu gets the same entry.
      final menus = <ReportCellRef>[];
      final paged = await pumpReportTable(
        tester,
        _result,
        onCellMenu: menus.add,
      );
      await paged.cell(2, 'account').rightClick();
      menus.single.copy.copyTable();
      await tester.pumpAndSettle();
      expect(clipboard.cells, table);
    });

    testWidgets('a finger: a long press of a cell of a table without a page '
        'menu opens the entries of the copying, without keys', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await pumpReportTable(tester, _result);
      // The mouse first: the first long touch after it opens the menu (the
      // finger decides, not the mode the layout is still in).
      await table.cell(0, 'Рахунок').click();
      await table.cell(1, 'dr').touchAndHold();
      expect(table.isInRange(1, 'dr'), isFalse);
      final menu = MenuHarness(tester);
      expect(menu.labels, [
        'Копіювати в буфер',
        'Копіювати з заголовками',
        'Копіювати рядок',
        'Копіювати таблицю',
      ]);
      await menu.choose(const Key(TableCopyIds.copyRow));
      expect(clipboard.cells, [
        ['361', '16.03.2026', '7', ''],
      ]);
      // The mouse held long is a click: no menu.
      await table.cell(2, 'dr').clickAndHold();
      expect(MenuHarness(tester).isOpen, isFalse);
    });
  });
}
