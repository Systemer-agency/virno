import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../harness_core/harness.dart';

Future<void> _pumpAlone(WidgetTester tester, Widget child) async {
  tester.view.physicalSize = const Size(1000, 600);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(body: child),
    ),
  );
  await tester.pumpAndSettle();
}

/// The grid of a gallery (key `grid`).
GridLookHarness _grid(WidgetTester tester) =>
    ScreenHarness(tester).byKey(GridLookHarness.kind, const Key('grid'));

void main() {
  _touchGroups();

  group('a table wider than its place', () {
    Future<DenseTableHarness> pump(
      WidgetTester tester, {
      KeyEventResult Function(KeyEvent, int)? onKey,
    }) async {
      await _pumpAlone(
        tester,
        DenseTable<String>(
          key: const Key('grid'),
          rows: const ['Січень', 'Лютий'],
          rowKey: (r) => r,
          autofocus: true,
          onKey: onKey,
          columns: [
            // Eight codes as wide as their sample: wider than the window.
            for (var i = 0; i < 8; i++)
              GridColumn(
                id: 'col$i',
                role: ColumnRole.code,
                label: 'Колонка $i',
                value: (r) => r,
                sample: 'Значення колонки',
              ),
          ],
        ),
      );
      return ScreenHarness(tester)
          .byKey(DenseTableHarness.kind, const Key('grid'));
    }

    testWidgets('← → move the cell of the cursor and the columns follow '
        'it; the thumb is always shown', (tester) async {
      final table = await pump(tester);
      expect(table.scrollsHorizontally, isTrue);
      expect(table.showsHorizontalThumb, isTrue);
      final keys = ScreenHarness(tester).keys;
      // The columns are as wide as their sample.
      final w = table.headerCellRect('Колонка 0').width;
      final view = table.visibleWidth;
      await keys.arrowRight();
      // «Колонка 1» is in view, so the columns stay.
      expect(table.currentColumn, 1);
      expect(table.horizontalOffset, 0);
      for (var i = 0; i < 4; i++) {
        await keys.arrowRight();
      }
      // «Колонка 5» (5w–6w) whole in the window
      expect(table.horizontalOffset, closeTo(6 * w - view, 1));
      for (var i = 0; i < 20; i++) {
        await keys.arrowRight();
      }
      // 8w − the window: no further than the last column
      expect(table.horizontalOffset, closeTo(8 * w - view, 1));
      // ↓ still moves the selection
      await keys.arrowDown();
      expect(table.selectedIndex, 1);
      for (var i = 0; i < 20; i++) {
        await keys.arrowLeft();
      }
      expect(table.horizontalOffset, 0);
    }, skip: tableLayoutOnly);

    testWidgets('the page that takes ← → itself keeps them', (tester) async {
      var heard = 0;
      final table = await pump(
        tester,
        onKey: (event, _) {
          if (event.logicalKey == LogicalKeyboardKey.arrowRight) {
            heard++;
            return KeyEventResult.handled;
          }
          return KeyEventResult.ignored;
        },
      );
      await ScreenHarness(tester).keys.arrowRight();
      expect(heard, 1);
      expect(table.horizontalOffset, 0);
    });
  });

  group('selection follows the rows', () {
    // A page whose buttons follow the selected row (the users page: «Видати
    // токен…» for an agent) reads it in onSelectionChanged. Rows that arrive
    // later, or a reload with a new row before the selected one, change that
    // row without a key press.
    Future<ValueNotifier<List<String>>> pump(
      WidgetTester tester,
      List<String> initial,
    ) async {
      final rows = ValueNotifier(initial);
      addTearDown(rows.dispose);
      var heard = '—';
      await _pumpAlone(
        tester,
        StatefulBuilder(
          builder: (context, setState) => Column(
            children: [
              Text('Обрано: $heard'),
              Expanded(
                child: ValueListenableBuilder<List<String>>(
                  valueListenable: rows,
                  builder: (_, list, _) => DenseTable<String>(
                    key: const Key('grid'),
                    rows: list,
                    rowKey: (r) => r,
                    onSelectionChanged: (_, r) => setState(() => heard = r),
                    columns: [
                      GridColumn(id: 'name', label: 'Ім\'я', value: (r) => r),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      );
      return rows;
    }

    testWidgets('rows loaded into an empty table are heard', (tester) async {
      final rows = await pump(tester, const []);
      expect(ScreenHarness(tester), showsText('Обрано: —'));
      rows.value = ['Бухгалтер'];
      await tester.pumpAndSettle();
      expect(ScreenHarness(tester), showsText('Обрано: Бухгалтер'));
    });

    testWidgets('a new row at the selected index is heard', (tester) async {
      final rows = await pump(tester, const ['Бухгалтер']);
      rows.value = ['Бот-аналітик', 'Бухгалтер'];
      await tester.pumpAndSettle();
      expect(ScreenHarness(tester), showsText('Обрано: Бот-аналітик'));
    });

    testWidgets('equal rows rebuilt are not a change', (tester) async {
      final rows = await pump(tester, const ['Бухгалтер']);
      rows.value = ['Бухгалтер'];
      await tester.pumpAndSettle();
      expect(ScreenHarness(tester), showsText('Обрано: —'));
    });
  });

  group('maxVisibleRows', () {
    Future<double> height(
      WidgetTester tester, {
      required int rows,
      int? max,
      bool footer = false,
    }) async {
      await _pumpAlone(
        tester,
        ListView(
          children: [
            DenseTable<int>(
              key: const Key('grid'),
              rows: [for (var i = 0; i < rows; i++) i],
              maxVisibleRows: max,
              emptyText: 'Порожньо',
              footer: footer
                  ? const GridFooter(children: [Text('Разом')])
                  : null,
              columns: [GridColumn(id: 'no', label: '№', value: (r) => '$r')],
            ),
          ],
        ),
      );
      return _grid(tester).size.height;
    }

    testWidgets('shows every row up to the limit', (tester) async {
      expect(
        await height(tester, rows: 3, max: 3),
        DsGridSize.roomy.heightFor(3),
      );
      expect(
        await height(tester, rows: 5, max: 3),
        DsGridSize.roomy.heightFor(3),
      );
      expect(
        await height(tester, rows: 2, max: 8, footer: true),
        DsGridSize.roomy.heightFor(2, footer: true),
      );
    }, skip: tableLayoutOnly);

    testWidgets('the thumb of a wide table lies under its last row', (
      tester,
    ) async {
      await _pumpAlone(
        tester,
        ListView(
          children: [
            DenseTable<int>(
              key: const Key('grid'),
              rows: const [0, 1],
              maxVisibleRows: 2,
              columns: [
                for (var c = 0; c < 20; c++)
                  GridColumn(
                    id: 'c$c',
                    label: 'Колонка $c',
                    value: (r) => 'значення $r',
                    role: ColumnRole.code,
                    sample: 'значення, широке як колонка',
                  ),
              ],
            ),
          ],
        ),
      );
      final grid = ScreenHarness(tester).first(DenseTableHarness.kind);
      expect(grid.showsHorizontalThumb, isTrue);
      expect(
        grid.rect.bottom - grid.row(1).rect.bottom,
        greaterThanOrEqualTo(DsGrid.thumbPlace),
      );
    }, skip: tableLayoutOnly);

    testWidgets('an empty table keeps room for its empty state', (
      tester,
    ) async {
      expect(
        await height(tester, rows: 0, max: 0),
        DsGridSize.roomy.heightFor(DsGrid.emptyStateRows),
      );
      expect(ScreenHarness(tester), showsText('Порожньо'));
      expect(tester.takeException(), isNull);
    }, skip: tableLayoutOnly);
  });
}

/// A table of three documents under an input mode scope, as in the app; the
/// events it reports go into [heard].
Future<DenseTableHarness> _pumpTouchable(
  WidgetTester tester,
  List<String> heard, {
  double width = 1000,
  bool menu = true,
}) async {
  tester.view.physicalSize = Size(width, 600);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      builder: (context, child) => InputModeScope(child: child!),
      home: Scaffold(
        body: DenseTable<String>(
          key: const Key('grid'),
          rows: const ['РН-1', 'РН-2', 'РН-3'],
          rowKey: (r) => r,
          onActivate: (_, r) => heard.add('відкрити $r'),
          onContextMenu: menu ? (_, r, _, _) => heard.add('меню $r') : null,
          columns: [
            // A number of a document as wide as a long one: the four columns do
            // not fit 600 px.
            GridColumn(
              id: 'number',
              role: ColumnRole.code,
              label: 'Номер',
              value: (r) => r,
              sample: 'РН-000000000000000001',
            ),
            GridColumn(
              id: 'comment',
              label: 'Коментар',
              value: (r) => 'коментар до $r',
            ),
            GridColumn(
              id: 'counterparty',
              label: 'Контрагент',
              value: (_) => 'ТОВ «Бета»',
              essential: true,
            ),
            GridColumn(
              id: 'sum',
              role: ColumnRole.amount,
              label: 'Сума',
              value: (_) => '100,00',
              essential: true,
            ),
          ],
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).byKey(DenseTableHarness.kind, const Key('grid'));
}

void _touchGroups() {
  group('touch (one touch opens, a long press selects)', () {
    testWidgets('one touch of a finger selects and opens the row', (
      tester,
    ) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard);
      await table.row(1).touch();
      expect(table.selectedIndex, 1);
      expect(heard, ['відкрити РН-2']);
    });

    testWidgets('a long press selects the row and opens its menu', (
      tester,
    ) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard);
      await table.row(2).touchAndHold();
      expect(table.selectedIndex, 2);
      expect(heard, ['меню РН-3']);
    });

    testWidgets('the mouse: a click selects, a double click opens', (
      tester,
    ) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard);
      await table.row(1).click();
      expect(table.selectedIndex, 1);
      expect(heard, isEmpty);
      await table.row(1).open();
      expect(heard, ['відкрити РН-2']);
    });

    testWidgets('a double click quicker than 40 ms opens too (вада 3)', (
      tester,
    ) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard);
      await table.row(2).quickDoubleClick();
      expect(heard, ['відкрити РН-3']);
    });

    testWidgets(
      'a row under the mouse does not change: only the cursor of the row is seen, as in BAS',
      (tester) async {
        final table = await _pumpTouchable(tester, <String>[]);
        await table.row(0).click();
        for (final i in [1, 0]) {
          final row = table.row(i);
          final before = row.inkFills;
          await row.hover();
          expect(row.inkFills, before, reason: 'row $i');
        }
      },
    );

    testWidgets('two clicks on two rows are no double click', (tester) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard);
      await table.row(0).tapWithoutSettle();
      await table.row(1).tap();
      expect(table.selectedIndex, 1);
      expect(heard, isEmpty);
    });

    testWidgets('the right button selects and opens the menu; a mouse '
        'held long does not', (tester) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard);
      await table.row(1).openMenu();
      expect(table.selectedIndex, 1);
      expect(heard, ['меню РН-2']);
      await table.row(2).clickAndHold();
      expect(table.selectedIndex, 2);
      expect(heard, ['меню РН-2']);
    });

    testWidgets('a finger after the mouse opens with its first touch', (
      tester,
    ) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard);
      await table.row(0).click();
      await table.row(2).touch();
      expect(heard, ['відкрити РН-3']);
      // The mouse again: a click only selects.
      await table.row(0).click();
      expect(heard, ['відкрити РН-3']);
    });

    testWidgets('the first touch after the mouse is not lost while the '
        'table turns to the touch mode under the finger', (tester) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard, width: 600);
      await table.row(0).click();
      await table.row(1).touchSlowly();
      expect(heard, ['відкрити РН-2']);
    });

    testWidgets('the tooltips of the cells are off in the touch mode', (
      tester,
    ) async {
      final heard = <String>[];
      final table = await _pumpTouchable(tester, heard, menu: false);
      expect(table.tooltipsShown, isTrue);
      await table.row(0).touch();
      expect(table.tooltipsShown, isFalse);
      await table.row(0).click();
      expect(table.tooltipsShown, isTrue);
    });
  });

  group('a swipe of a finger is no touch of a row (Т14 п. 2)', () {
    // The staffing on a phone: a finger that scrolls the positions starts
    // on some row; that row must not become the selected one (the workers
    // of the position followed it) nor open.
    Future<(DenseTableHarness, List<String>)> pump(
      WidgetTester tester, {
      double width = 1000,
    }) async {
      final heard = <String>[];
      tester.view.physicalSize = Size(width, 600);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          builder: (context, child) => InputModeScope(child: child!),
          home: Scaffold(
            body: DenseTable<String>(
              key: const Key('grid'),
              rows: [for (var i = 1; i <= 60; i++) 'Посада $i'],
              rowKey: (r) => r,
              onSelectionChanged: (_, r) => heard.add('виділено $r'),
              onActivate: (_, r) => heard.add('відкрити $r'),
              onContextMenu: (_, r, _, _) => heard.add('меню $r'),
              columns: [
                GridColumn(id: 'position', label: 'Посада', value: (r) => r),
                // A code as wide as its sample: the table is wider than 700.
                GridColumn(
                  id: 'division',
                  role: ColumnRole.code,
                  label: 'Підрозділ',
                  value: (_) => 'Склад',
                  sample: 'Склад готової продукції № 1 у місті Києві, вул. Хрещатик',
                ),
                GridColumn(
                  id: 'salary',
                  role: ColumnRole.amount,
                  label: 'Оклад',
                  value: (_) => '12 000,00',
                  essential: true,
                ),
              ],
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final table = ScreenHarness(tester)
          .byKey(DenseTableHarness.kind, const Key('grid'));
      return (table, heard);
    }

    testWidgets('a swipe up scrolls the rows and keeps the selection', (
      tester,
    ) async {
      final (table, heard) = await pump(tester);
      expect(table.selectedIndex, 0);
      await table.row(3).swipe(const Offset(0, -250));
      expect(table.verticalOffset, greaterThan(0));
      expect(table.selectedIndex, 0);
      expect(heard, isEmpty);
      // A touch after it still opens the row it touches.
      await table.row(table.selectedPosition + 9).touch();
      expect(table.selectedIndex, 9);
      expect(heard, ['виділено Посада 10', 'відкрити Посада 10']);
    });

    testWidgets('a swipe sideways over a wide table keeps the selection', (
      tester,
    ) async {
      // Wider than a phone: «auto» lays the rows out as a table.
      final (table, heard) = await pump(tester, width: 700);
      expect(table.scrollsHorizontally, isTrue);
      await table.row(2).swipe(const Offset(-200, 0));
      expect(table.horizontalOffset, greaterThan(0));
      expect(table.selectedIndex, 0);
      expect(heard, isEmpty);
    }, skip: tableLayoutOnly);

    testWidgets('the mouse still selects at its press', (tester) async {
      final (table, heard) = await pump(tester);
      await table.row(4).click();
      expect(table.selectedIndex, 4);
      expect(heard, ['виділено Посада 5']);
    });
  });

  group('the empty state of a table wider than its place (Т14 п. 1)', () {
    Future<DenseTableHarness> pump(WidgetTester tester) async {
      tester.view.physicalSize = const Size(390, 600);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          home: Scaffold(
            body: DenseTable<String>(
              key: const Key('grid'),
              rows: const [],
              emptyText: 'Затвердженої звітності за 2026 рік немає',
              columns: [
                for (final l in [
                  'Дата',
                  'Форма',
                  'Період',
                  'Хто',
                  'Коли',
                  'Де',
                  'Звідки',
                  'Навіщо',
                  'Примітка',
                ])
                  GridColumn(id: l, label: l, value: (r) => r),
              ],
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      return ScreenHarness(tester)
          .byKey(DenseTableHarness.kind, const Key('grid'));
    }

    testWidgets('stands in the middle of the visible part, also when the '
        'columns are scrolled', (tester) async {
      final table = await pump(tester);
      expect(table.scrollsHorizontally, isTrue);
      expect(table.emptyText, 'Затвердженої звітності за 2026 рік немає');
      void inView() {
        final r = table.emptyStateRect!;
        expect(r.left, greaterThanOrEqualTo(0));
        expect(r.right, lessThanOrEqualTo(table.visibleWidth));
        expect(r.center.dx, moreOrLessEquals(table.visibleWidth / 2));
      }

      inView();
      await table.scrollHorizontallyTo(300);
      expect(table.horizontalOffset, 300);
      inView();
    }, skip: tableLayoutOnly);
  });

  group('essential columns of a narrow table (вада 11)', () {
    testWidgets('a table that fits keeps the order of its columns', (
      tester,
    ) async {
      final table = await _pumpTouchable(tester, [], width: 1000);
      expect(table.shownColumns, ['Номер', 'Коментар', 'Контрагент', 'Сума']);
      expect(table.scrollsHorizontally, isFalse);
    });

    testWidgets('a narrow one shows the essential ones first: the amount '
        'stays in view', (tester) async {
      final table = await _pumpTouchable(tester, [], width: 600);
      expect(table.shownColumns, ['Контрагент', 'Сума', 'Номер', 'Коментар']);
      expect(table.scrollsHorizontally, isTrue);
      expect(table.rightEdgeOf('Сума'), lessThanOrEqualTo(table.visibleWidth));
      expect(table.cell(0, 'Сума').text, '100,00');
      expect(table.cell(0, 'Номер').text, 'РН-1');
    }, skip: tableLayoutOnly);
  });
}
