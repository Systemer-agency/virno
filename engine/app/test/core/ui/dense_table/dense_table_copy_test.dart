import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/action_menu/action_menu.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/ui/table_selection/table_selection.dart';

import '../../../harness_core/harness.dart';
import '../table_selection/table_selection_harness.dart';

/// A journal document: a date, a number, a counterparty, an amount.
typedef _Doc = ({String date, String number, String party, String sum});

const _docs = <_Doc>[
  (
    date: '15.03.2026',
    number: 'РН-000012',
    party: 'ТОВ «Альфа»',
    sum: '1 234,50',
  ),
  (
    date: '16.03.2026',
    number: 'РН-000013',
    party: 'ТОВ "Бета"',
    sum: '20 000,00',
  ),
  (date: '17.03.2026', number: 'РН-000014', party: 'ФОП Гамма', sum: '7,00'),
];

Future<DenseTableHarness> _pump(
  WidgetTester tester, {
  void Function(int, _Doc, Offset, List<ActionMenuEntry>)? onContextMenu,
  void Function(int, _Doc)? onActivate,
  KeyEventResult Function(KeyEvent, int)? onKey,
  bool autofocus = true,
  GridLayout layout = GridLayout.table,
  List<_Doc> rows = _docs,
  bool keyed = true,
  bool withDate = true,
}) async {
  tester.view.physicalSize = const Size(1000, 600);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      builder: (context, child) => InputModeScope(child: child!),
      home: Scaffold(
        body: DenseTable<_Doc>(
          key: const Key('grid'),
          layout: layout,
          rows: rows,
          rowKey: keyed ? (d) => d.number : null,
          autofocus: autofocus,
          onContextMenu: onContextMenu,
          onActivate: onActivate,
          onKey: onKey,
          columns: [
            // A state icon without a label has nothing to paste.
            GridColumn(
              id: 'mark',
              role: ColumnRole.mark,
              label: '',
              value: (_) => '',
              builder: (_, _) => const Icon(DsIcons.tick, size: 16),
            ),
            if (withDate)
              GridColumn(
                id: 'date',
                role: ColumnRole.date,
                label: 'Дата',
                value: (d) => d.date,
              )
            else
              GridColumn(id: 'day', label: 'День', value: (d) => d.date),
            GridColumn(
              id: 'number',
              role: ColumnRole.code,
              label: 'Номер',
              value: (d) => d.number,
            ),
            GridColumn(id: 'party', label: 'Контрагент', value: (d) => d.party),
            GridColumn(
              id: 'sum',
              role: ColumnRole.amount,
              label: 'Сума',
              value: (d) => d.sum,
            ),
          ],
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).byKey(DenseTableHarness.kind, const Key('grid'));
}

bool _marked(DenseTableHarness table, int row, String column) =>
    table.cell(row, column).first(TableRangeMarkHarness.kind).isSelected;

void main() {
  group('copying a list as in a spreadsheet', () {
    testWidgets('Ctrl+C copies the cell under the cursor; ← → move the '
        'column; a number goes without the separators of thousands', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      final keys = ScreenHarness(tester).keys;
      // The first column with a name, not the icon of the state.
      expect(table.currentColumn, 1);
      await keys.copyCells();
      expect(clipboard.last, '15.03.2026');
      expect(ScreenHarness(tester).snack.message, 'Скопійовано значення');
      for (var i = 0; i < 3; i++) {
        await keys.arrowRight();
      }
      expect(table.currentColumn, 4);
      await keys.copyCellsIns();
      expect(clipboard.last, '1234,50');
      // The cursor stays on the last column.
      await keys.arrowRight();
      expect(table.currentColumn, 4);
    });

    testWidgets('Shift+arrows select a rectangle from the cursor, which '
        'stays; Ctrl+C gives TSV, Ctrl+Shift+C the headers first', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      final keys = ScreenHarness(tester).keys;
      await keys.arrowRight(); // «Номер» of the first row
      await keys.shift(LogicalKeyboardKey.arrowDown);
      await keys.shift(LogicalKeyboardKey.arrowRight);
      await keys.shift(LogicalKeyboardKey.arrowRight);
      expect(table.selectedIndex, 0);
      expect(table.currentColumn, 2);
      expect(_marked(table, 1, 'Сума'), isTrue);
      expect(_marked(table, 1, 'Дата'), isFalse);
      expect(_marked(table, 2, 'Номер'), isFalse);
      await keys.copyCells();
      expect(clipboard.cells, [
        ['РН-000012', 'ТОВ «Альфа»', '1234,50'],
        ['РН-000013', '"ТОВ ""Бета"""', '20000,00'],
      ]);
      expect(
        ScreenHarness(tester).snack.message,
        'Скопійовано: 2 рядки × 3 колонки',
      );
      await keys.copyWithHeaders();
      expect(clipboard.cells.first, ['Номер', 'Контрагент', 'Сума']);
      // A move without Shift drops the range.
      await keys.arrowDown();
      expect(table.range, isNull);
      expect(_marked(table, 1, 'Сума'), isFalse);
    });

    testWidgets('the keys of a list stay: Enter opens the cursor row after '
        '← → and a range, a letter and the ← → of the page go to the page', (
      tester,
    ) async {
      final heard = <String>[];
      var pageTakesArrows = false;
      final table = await _pump(
        tester,
        onActivate: (_, d) => heard.add('відкрити ${d.number}'),
        onKey: (event, selected) {
          if (event is! KeyDownEvent) return KeyEventResult.ignored;
          final arrow =
              event.logicalKey == LogicalKeyboardKey.arrowLeft ||
              event.logicalKey == LogicalKeyboardKey.arrowRight;
          if (arrow && pageTakesArrows) {
            heard.add('сторінка ${event.logicalKey.keyLabel}');
            return KeyEventResult.handled;
          }
          if (event.character case final c? when c.isNotEmpty && !arrow) {
            heard.add('набір $c');
            return KeyEventResult.handled;
          }
          return KeyEventResult.ignored;
        },
      );
      final keys = ScreenHarness(tester).keys;
      await keys.arrowRight();
      await keys.arrowDown();
      await keys.shift(LogicalKeyboardKey.arrowDown);
      await keys.enter();
      // The cursor row, not the extent of the range.
      expect(heard, ['відкрити РН-000013']);
      expect(table.selectedIndex, 1);
      heard.clear();
      await keys.typeKeys('а');
      expect(heard, ['набір а']);
      heard.clear();
      // A page that takes ← → itself keeps them.
      pageTakesArrows = true;
      await keys.arrowRight();
      expect(heard, ['сторінка Arrow Right']);
      expect(table.currentColumn, 2);
    });

    testWidgets('Ctrl+A copies every row with every column that has a text', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      await ScreenHarness(tester).keys.selectAll();
      expect(_marked(table, 2, 'Дата'), isTrue);
      await ScreenHarness(tester).keys.copyWithHeaders();
      expect(clipboard.cells, [
        ['Дата', 'Номер', 'Контрагент', 'Сума'],
        ['15.03.2026', 'РН-000012', 'ТОВ «Альфа»', '1234,50'],
        ['16.03.2026', 'РН-000013', '"ТОВ ""Бета"""', '20000,00'],
        ['17.03.2026', 'РН-000014', 'ФОП Гамма', '7,00'],
      ]);
    });

    testWidgets('the mouse: a click sets the cell, Shift+click extends the '
        'range, a drag selects the cells it passes', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      await table.cell(0, 'Дата').click();
      expect(table.currentColumn, 1);
      await table.cell(2, 'Номер').shiftClick();
      // The cursor row stays where the range started.
      expect(table.selectedIndex, 0);
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.cells, [
        ['15.03.2026', 'РН-000012'],
        ['16.03.2026', 'РН-000013'],
        ['17.03.2026', 'РН-000014'],
      ]);
      await table.cell(1, 'Контрагент').dragWithMouseTo(table.cell(2, 'Сума'));
      expect(table.selectedIndex, 1);
      expect(_marked(table, 2, 'Сума'), isTrue);
      expect(_marked(table, 0, 'Сума'), isFalse);
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.cells, [
        ['"ТОВ ""Бета"""', '20000,00'],
        ['ФОП Гамма', '7,00'],
      ]);
    });

    // In the browser of a Mac the menu of the app came after the menu of
    // the browser, and not always
    testWidgets('the right button: the menu of the row at the press, the '
        'first time and every time', (tester) async {
      final table = await _pump(tester);
      final menu = MenuHarness(tester);
      for (final row in [2, 0, 2]) {
        late bool atPress;
        await table.row(row).rightPress(() async => atPress = menu.isOpen);
        expect(atPress, isTrue, reason: 'row $row: open before the release');
        expect(menu.isOpen, isTrue, reason: 'the release keeps it open');
        await table.press(LogicalKeyboardKey.escape);
        expect(menu.isOpen, isFalse);
      }
    });

    testWidgets('the menu of the row: the page gets the entries of the '
        'copying; without a page menu the table shows them alone', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      List<ActionMenuEntry>? given;
      await _pump(tester, onContextMenu: (_, _, _, copy) => given = copy);
      final table = ScreenHarness(tester)
          .byKey(DenseTableHarness.kind, const Key('grid'));
      await table.row(1).openMenu();
      expect(
        [for (final e in given!) e.id],
        [
          TableCopyIds.copy,
          TableCopyIds.copyWithHeaders,
          TableCopyIds.copyRow,
          TableCopyIds.copyTable,
        ],
      );

      final alone = await _pump(tester);
      await alone.row(2).openMenu();
      final menu = MenuHarness(tester);
      expect(menu.labels, [
        'Копіювати в буфер Ctrl+C', // the keys under the label
        'Копіювати з заголовками Ctrl+Shift+C',
        'Копіювати рядок',
        'Копіювати таблицю Ctrl+A, Ctrl+Shift+C',
      ]);
      await menu.choose(const Key(TableCopyIds.copyRow));
      expect(clipboard.cells, [
        ['17.03.2026', 'РН-000014', 'ФОП Гамма', '7,00'],
      ]);
    });

    /// Selects the cells from «Номер» to «Контрагент» in the first two rows.
    Future<void> selectTwoRows(WidgetTester tester) async {
      final keys = ScreenHarness(tester).keys;
      await keys.arrowRight();
      await keys.shift(LogicalKeyboardKey.arrowDown);
      await keys.shift(LogicalKeyboardKey.arrowRight);
    }

    // Another period, a filter or a page of a server-side order gives as many
    // rows, but different ones, and a range left at their positions would make
    // Ctrl+C copy them.
    testWidgets('other rows, as many of them: the range is gone, Ctrl+C '
        'copies the cell under the cursor', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      await selectTwoRows(tester);
      expect(table.range, isNotNull);
      const april = <_Doc>[
        (date: '01.04.2026', number: 'РН-1', party: 'ФОП Дельта', sum: '1,00'),
        (date: '02.04.2026', number: 'РН-2', party: 'ФОП Іскра', sum: '2,00'),
        (date: '03.04.2026', number: 'РН-3', party: 'ФОП Клен', sum: '3,00'),
      ];
      await _pump(tester, rows: april);
      expect(table.range, isNull);
      expect(_marked(table, 1, 'Контрагент'), isFalse);
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.last, 'РН-1');
    });

    testWidgets('the same rows in another order: the range is gone', (
      tester,
    ) async {
      final table = await _pump(tester);
      await selectTwoRows(tester);
      await _pump(tester, rows: [_docs[1], _docs[0], _docs[2]]);
      expect(table.range, isNull);
    });

    testWidgets('the same rows read again keep the range — with a key and '
        'without one; the rows below it may change', (tester) async {
      final clipboard = CopiedText(tester);
      for (final keyed in [true, false]) {
        await tester.pumpWidget(const SizedBox());
        final table = await _pump(tester, keyed: keyed);
        await selectTwoRows(tester);
        await _pump(
          tester,
          keyed: keyed,
          rows: [
            _docs[0],
            // The amount of the document has changed, the document itself has
            // not.
            if (keyed)
              (
                date: _docs[1].date,
                number: _docs[1].number,
                party: _docs[1].party,
                sum: '30 000,00',
              )
            else
              _docs[1],
            const (date: '', number: 'РН-9', party: 'ФОП Липа', sum: ''),
          ],
        );
        expect(table.range, isNotNull, reason: 'keyed: $keyed');
        await ScreenHarness(tester).keys.copyCells();
        expect(clipboard.cells, [
          ['РН-000012', 'ТОВ «Альфа»'],
          ['РН-000013', '"ТОВ ""Бета"""'],
        ], reason: 'keyed: $keyed');
      }
    });

    testWidgets('other columns, as many of them: the range is gone', (
      tester,
    ) async {
      final table = await _pump(tester);
      await selectTwoRows(tester);
      await _pump(tester, withDate: false);
      expect(table.range, isNull);
    });

    testWidgets('a sorted list is copied in the order of the screen', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      await table.sortBy('Сума');
      await table.sortBy('Сума'); // ↓
      await ScreenHarness(tester).keys.home();
      await ScreenHarness(tester).keys.arrowRight(); // «Номер»
      await ScreenHarness(tester).keys.shift(LogicalKeyboardKey.end);
      await ScreenHarness(tester).keys.copyCells();
      expect(clipboard.cells, [
        ['РН-000013'],
        ['РН-000012'],
        ['РН-000014'],
      ]);
    });

    // A click on a header (a sort) must move the keyboard into the list;
    // otherwise it stays where it was, in a field beside the list or nowhere.
    testWidgets('a click on a header takes the keyboard into the list: '
        'Ctrl+A and Ctrl+C copy it sorted at once', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester, autofocus: false);
      expect(table.hasFocus, isFalse);
      await table.sortBy('Сума');
      await table.sortBy('Сума'); // ↓
      expect(table.hasFocus, isTrue);
      await ScreenHarness(tester).keys.selectAll();
      await ScreenHarness(tester).keys.copyCells();
      expect(
        [for (final row in clipboard.cells) row[1]],
        ['РН-000013', 'РН-000012', 'РН-000014'],
      );
    });

    testWidgets('«Копіювати таблицю»: every row in the order of the screen '
        'with the headers; the selection stays; «Скопійовано 3 рядки»', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      await table.sortBy('Сума');
      await table.sortBy('Сума'); // ↓
      await ScreenHarness(tester).keys.home();
      await ScreenHarness(tester).keys.shift(LogicalKeyboardKey.arrowDown);
      final range = table.range;
      expect(range, isNotNull);
      await table.row(0).openMenu();
      await MenuHarness(tester).choose(const Key(TableCopyIds.copyTable));
      expect(clipboard.cells, [
        // The icon column without a label has nothing to paste.
        ['Дата', 'Номер', 'Контрагент', 'Сума'],
        ['16.03.2026', 'РН-000013', '"ТОВ ""Бета"""', '20000,00'],
        ['15.03.2026', 'РН-000012', 'ТОВ «Альфа»', '1234,50'],
        ['17.03.2026', 'РН-000014', 'ФОП Гамма', '7,00'],
      ]);
      expect(ScreenHarness(tester).snack.message, 'Скопійовано 3 рядки');
      expect(table.range, range);
    });

    testWidgets('a finger: a long press of a row opens the same menu, the '
        'labels without keys, no range', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      await table.row(1).touchAndHold();
      expect(table.selectedIndex, 1);
      expect(table.range, isNull);
      final menu = MenuHarness(tester);
      expect(menu.labels, [
        'Копіювати в буфер',
        'Копіювати з заголовками',
        'Копіювати рядок',
        'Копіювати таблицю',
      ]);
      await menu.choose(const Key(TableCopyIds.copyRow));
      expect(clipboard.cells, [
        ['16.03.2026', 'РН-000013', '"ТОВ ""Бета"""', '20000,00'],
      ]);
      expect(ScreenHarness(tester).snack.message, 'Скопійовано 1 рядок');
    });

    testWidgets('a finger on a card: the same menu; «Копіювати таблицю» '
        'copies every column of the list', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester, layout: GridLayout.cards);
      expect(table.showsCards, isTrue);
      await table.row(2).touchAndHold();
      final menu = MenuHarness(tester);
      expect(menu.labels.last, 'Копіювати таблицю');
      await menu.choose(const Key(TableCopyIds.copyTable));
      expect(clipboard.cells.first, ['Дата', 'Номер', 'Контрагент', 'Сума']);
      expect(clipboard.cells.length, 4);
    });
  });
  // On a Mac the shortcut is Command+C, not Ctrl+C. The same table keys take ⌘
  // on a Mac; a grid's Ctrl+C and Ctrl+A also copy there.
  group('copying on a Mac', () {
    final mac = TargetPlatformVariant.only(TargetPlatform.macOS);

    testWidgets('⌘C copies the cell, ⌘A selects the table, ⇧⌘C copies it '
        'with the headers', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      final keys = ScreenHarness(tester).keys;
      await keys.chord([LogicalKeyboardKey.metaLeft], LogicalKeyboardKey.keyC);
      expect(clipboard.last, '15.03.2026');
      await keys.chord([LogicalKeyboardKey.metaLeft], LogicalKeyboardKey.keyA);
      expect(_marked(table, 2, 'Дата'), isTrue);
      await keys.chord([
        LogicalKeyboardKey.metaLeft,
        LogicalKeyboardKey.shiftLeft,
      ], LogicalKeyboardKey.keyC);
      expect(clipboard.cells.first, ['Дата', 'Номер', 'Контрагент', 'Сума']);
      expect(clipboard.cells, hasLength(4));
    }, variant: mac);

    testWidgets('Ctrl+C and Ctrl+A copy on a Mac too', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      final keys = ScreenHarness(tester).keys;
      await keys.ctrl(LogicalKeyboardKey.keyA);
      expect(_marked(table, 1, 'Сума'), isTrue);
      await keys.ctrl(LogicalKeyboardKey.keyC);
      expect(clipboard.cells, hasLength(3));
    }, variant: mac);

    testWidgets('the menu of a row says ⌘C, ⇧⌘C, ⌘A', (tester) async {
      final table = await _pump(tester);
      await table.row(0).openMenu();
      expect(MenuHarness(tester).labels, [
        'Копіювати в буфер ⌘C',
        'Копіювати з заголовками ⇧⌘C',
        'Копіювати рядок',
        'Копіювати таблицю ⌘A, ⇧⌘C',
      ]);
    }, variant: mac);

    testWidgets('on Linux ⌘ (the Super key) copies nothing, the menu says '
        'Ctrl', (tester) async {
      final clipboard = CopiedText(tester);
      final table = await _pump(tester);
      final keys = ScreenHarness(tester).keys;
      await keys.chord([LogicalKeyboardKey.metaLeft], LogicalKeyboardKey.keyC);
      expect(clipboard.texts, isEmpty);
      await keys.copyCells();
      expect(clipboard.last, '15.03.2026');
      await table.row(0).openMenu();
      expect(MenuHarness(tester).labels.first, 'Копіювати в буфер Ctrl+C');
    }, variant: TargetPlatformVariant.only(TargetPlatform.linux));
  });
}
