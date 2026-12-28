// ListBuilder: the list screen of the actions over the rows.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import 'list_builder_harness.dart';

const _rows = ['Перший', 'Другий', 'Третій'];

/// «Створити» (Ins) and «Змінити» (F2) of the selected row, that log
/// what they ran on; «Змінити» is unavailable on [locked].
List<AppAction> Function(String?) _actions(
  List<String> log, {
  String? locked,
  String? reason,
}) =>
    (selected) => [
      AppAction(
        id: 'create',
        label: 'Створити',
        shortcut: AppCommands.create,
        primary: true,
        run: () async {
          log.add('create');
          return null;
        },
      ),
      AppAction(
        id: 'open',
        label: 'Змінити',
        shortcut: AppCommands.open,
        enabled: selected != null && selected != locked,
        disabledReason: reason,
        run: () async {
          log.add('open $selected');
          return null;
        },
      ),
    ];

void main() {
  _touchTests();

  testWidgets('the buttons name their keys in the tooltips and follow the '
      'selected row', (tester) async {
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions([], locked: 'Другий'),
    );
    final list = screen.first(ListBuilderHarness.kind);
    expect(list.actions.labels, ['Створити', 'Змінити']);
    expect(list.actions.reasonOf('create'), 'Створити (Ins)');
    expect(list.table.columnTexts('Назва'), _rows);
    expect(list.actions.canRun('open'), isTrue);
    await list.selectRow('Другий');
    expect(list.actions.canRun('open'), isFalse);
    await list.selectRow('Третій');
    expect(list.actions.canRun('open'), isTrue);
  });

  testWidgets('a phone: the main button stays above the rows, the others are '
      'in «⋮»', (tester) async {
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: (selected) => [
        ..._actions([])(selected),
        AppAction(id: 'copy', label: 'Скопіювати', run: () async => null),
      ],
      window: WindowSize.phone,
    );
    final list = screen.first(ListBuilderHarness.kind);
    expect(list.actions.labels, contains(startsWith('Створити')));
    expect(list.actions.labels, isNot(contains(startsWith('Змінити'))));
    expect(list.actions.labels, isNot(contains('Скопіювати')));
    final menu = await screen.first(ActionMoreButtonHarness.kind).open();
    expect(menu.ids, ['open', 'copy']);
  });

  testWidgets('«Таблиця / Картки» in the bar of the list: the rows become '
      'cards and back, the selected row and the keys stay', (tester) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions(log),
    );
    final list = screen.first(ListBuilderHarness.kind);
    expect(list.layoutToggle.shown, 'Таблиця');
    expect(list.table.showsCards, isFalse);
    await list.selectRow('Другий');
    await list.layoutToggle.cards();
    expect(list.table.showsCards, isTrue);
    expect(list.layoutToggle.shown, 'Картки');
    expect(list.table.card(1).title, 'Другий');
    expect(list.table.selectedIndex, 1);
    // The bar shows the switch: the cards have no second one.
    expect(screen.count(GridLayoutToggleHarness.kind), 1);
    await list.table.focus();
    await screen.keys.enter();
    expect(log, ['open Другий']);
    await list.layoutToggle.table();
    expect(list.table.showsCards, isFalse);
    expect(list.table.selectedIndex, 1);
  });

  testWidgets('Enter, F2 and a double click open the row; Ins creates', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions(log),
    );
    final list = screen.first(ListBuilderHarness.kind);
    expect(list.table.hasFocus, isTrue);
    await screen.keys.enter();
    expect(log, ['open Перший']);
    await screen.keys.arrowDown();
    await screen.keys.edit();
    expect(log, ['open Перший', 'open Другий']);
    await list.table.rowWithText('Третій').open();
    expect(log, ['open Перший', 'open Другий', 'open Третій']);
    await screen.keys.insertRow();
    expect(log.last, 'create');
  });

  testWidgets('Enter in the frame of ↓ opens the row under the cursor', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions(log),
    );
    final list = screen.first(ListBuilderHarness.kind);
    await list.table.focus();
    // Both keys before the next frame, as a fast hand does.
    await screen.keys.send(LogicalKeyboardKey.arrowDown);
    await screen.keys.send(LogicalKeyboardKey.enter);
    await HarnessSettle.run(tester);
    expect(log, ['open Другий']);
  });

  testWidgets('a key of an action in the frame of ↓ runs it for the row under '
      'the cursor', (tester) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: (selected) => [
        AppAction(
          id: 'markDeletion',
          label: 'Позначити на вилучення',
          shortcut: AppCommands.markDeletion,
          run: () async {
            log.add('mark $selected');
            return null;
          },
        ),
      ],
    );
    final list = screen.first(ListBuilderHarness.kind);
    await list.table.focus();
    await screen.keys.send(LogicalKeyboardKey.arrowDown);
    await screen.keys.send(LogicalKeyboardKey.delete);
    await HarnessSettle.run(tester);
    expect(log, ['mark Другий']);
  });

  testWidgets('an unavailable «open» does nothing on Enter', (tester) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions(log, locked: 'Перший'),
    );
    await screen.keys.enter();
    await screen.keys.edit();
    expect(log, isEmpty);
  });

  testWidgets('Enter and F2 of an unavailable «open» with a reason say it', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions(log, locked: 'Перший', reason: 'Запис закрито'),
    );
    await screen.keys.edit();
    expect(log, isEmpty);
    expect(screen.first(SnackHarness.kind).message, 'Запис закрито');
  });

  testWidgets('the old rows stay while the list reloads, with a line under '
      'the header', (tester) async {
    final data = ListRows(_rows);
    final screen = await pumpListScreen(tester, data);
    final list = screen.first(ListBuilderHarness.kind);
    final hold = Completer<void>();
    data
      ..hold = hold.future
      ..rows = ['Четвертий'];
    // Reload: the provider answers only when the test lets it.
    await data.reload(tester);
    expect(data.loads, 2);
    expect(list.table.columnTexts('Назва'), _rows);
    // A quiet line under the header shows that the rows are being reloaded (old
    // rows are not left on screen without a sign).
    expect(list.table.reloading, isTrue);
    hold.complete();
    await HarnessSettle.run(tester);
    expect(list.table.columnTexts('Назва'), ['Четвертий']);
    expect(list.table.reloading, isFalse);
  });

  testWidgets('an error offers «Повторити»; no rows — the empty text', (
    tester,
  ) async {
    final data = ListRows(const [])..error = StateError('немає зв\'язку');
    final screen = await pumpListScreen(tester, data);
    final list = screen.first(ListBuilderHarness.kind);
    expect(list.state.hasError, isTrue);
    expect(list.state.error.canRetry, isTrue);
    data.error = null;
    await list.state.error.retry();
    expect(list.state.hasError, isFalse);
    expect(list.table.isEmpty, isTrue);
    expect(list.table.emptyText, 'Рядків немає');
  });

  testWidgets('the table keeps its sort under the id and fills the place', (
    tester,
  ) async {
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions([]),
      filters: const Text('Відбір'),
    );
    final list = screen.first(ListBuilderHarness.kind);
    expect(list.sortId, 'test.list');
    expect(list, showsText('Відбір'));
    expect(list.size, const Size(1280, 700));
    // The table lies on its sheet at the margins of the page.
    expect(list.table.rect.left, DsPage.gutter);
    expect(list.table.rect.right, 1280 - DsPage.gutter);
    expect(list.table.rect.bottom, 700 - DsPage.gutter);
  });
}

void _touchTests() {
  testWidgets('a finger: one touch opens the row, the buttons lose their '
      'keys', (tester) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions(log),
    );
    final list = screen.first(ListBuilderHarness.kind);
    await list.touchRow('Другий');
    expect(log, ['open Другий']);
    expect(list.actions.labels, ['Створити', 'Змінити']);
  });

  testWidgets('a long press: the menu of the actions of that very row', (
    tester,
  ) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions(log, locked: 'Другий', reason: 'Рядок заблоковано'),
    );
    final list = screen.first(ListBuilderHarness.kind);
    var menu = await list.holdRow('Другий');
    expect(list.table.selectedIndex, 1);
    expect(menu.ids, ['create', 'open']);
    expect(menu.labelOf('open'), 'Змінити');
    expect(menu.canRun('open'), isFalse);
    expect(menu.reasonOf('open'), 'Рядок заблоковано');
    await screen.keys.escape();
    menu = await list.holdRow('Третій');
    expect(menu.canRun('open'), isTrue);
    await menu.touchEntry('open');
    expect(log, ['open Третій']);
  });

  testWidgets('the right button: the same menu, with the keys', (tester) async {
    final log = <String>[];
    final screen = await pumpListScreen(
      tester,
      ListRows(_rows),
      actions: _actions(log),
    );
    final list = screen.first(ListBuilderHarness.kind);
    final menu = await list.rowMenu('Третій');
    expect(menu.labelOf('create'), 'Створити (Ins)');
    expect(menu.labelOf('open'), 'Змінити (F2)');
    await menu.choose('open');
    expect(log, ['open Третій']);
    // Every action of a list is on a button.
    expect(screen.first(ActionHostHarness.kind).withoutTarget, isEmpty);
  });
}
