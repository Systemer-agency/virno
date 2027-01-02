// Checks «Налаштування програми» (`ProgramSettingsView`): the program settings
// by module with their values, defaults, bounds and state; changing a value in
// the editor of its unit and returning to the default, both from the keyboard;
// the search and the module filter; the organization level; the screen of a
// user without the right to change them.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/routes.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import '../../settings_fixtures.dart';
import 'program_settings_view_harness.dart';

const _window = 'Вікно пошуку авансових звітів, днів';
const _aging = 'Інтервали прострочення боргу, днів';
const _limit = 'Поріг попередження про ліміт доходу, %';
const _attachment = 'Найбільший розмір вкладення, КБ';
const _horizon = 'Горизонт нагадувань про строки, днів';
const _remind = 'Нагадувати про прострочені строки';

Future<(TestApp, ProgramSettingsViewHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  String location = AppRoutes.programSettings,
  bool foldedMenu = false,
}) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: location,
    foldedMenu: foldedMenu,
  );
  return (app, app.harness(ProgramSettingsViewHarness.kind));
}

void main() {
  group('Налаштування програми', () {
    testWidgets('lists the settings by modules: the value with its unit, the '
        'default, the bounds and the state; the core under «Загальні»', (
      tester,
    ) async {
      final rpc = programSettingsRpc(
        stored: {('cash.advance_report_window_days', ''): 5},
      );
      final (_, view) = await _open(tester, rpc);
      expect(view.table.columns, [
        'Модуль',
        'Налаштування',
        'Значення',
        'Типове',
        'Межі',
        'Стан',
      ]);
      // By the module label, then by the name of the setting.
      expect(view.table.columnTexts('Налаштування'), [
        _window,
        _attachment,
        _horizon,
        _remind,
        _aging,
        _limit,
      ]);
      expect(view.table.columnTexts('Модуль'), [
        'Банк і каса',
        'Загальні',
        'Зарплата і кадри',
        'Зарплата і кадри',
        'Продаж і закупівля',
        'ФОП і єдиний податок',
      ]);
      expect(view.cell(_window, 'Значення').text, '5 днів');
      expect(view.cell(_window, 'Типове').text, '60 днів');
      expect(view.cell(_window, 'Межі').text, 'від 1 до 366 днів');
      expect(view.changedBadge(_window).label, 'Змінено для бази');
      expect(
        view.cell(_window, 'Стан').tooltip,
        'Змінено 20.03.2026 10:15 (Олена Бухгалтерська)',
      );
      expect(view.cell(_aging, 'Значення').text, '30, 60, 90 днів');
      expect(view.cell(_limit, 'Значення').text, '80 %');
      expect(view.cell(_attachment, 'Значення').text, '20\u00a0480 КБ');
      expect(view.cell(_attachment, 'Межі').text, 'від 1 до 23\u00a0552 КБ');
      expect(view.cell(_remind, 'Значення').text, 'так');
      expect(view.cell(_remind, 'Межі').text, '');
      expect(view.cell(_horizon, 'Стан').text, 'Типове');
      expect(view.changedBadge(_horizon), isNotShown);
      // The values of the active organization are requested.
      expect(rpc.lastParams('settings.list'), {'org': orgId});
    });

    testWidgets('the panel under the list describes the setting under the '
        'cursor: what it affects, the default, the bounds, the level', (
      tester,
    ) async {
      final (_, view) = await _open(tester, programSettingsRpc());
      await view.focusRow(_horizon);
      expect(view.panel.title, _horizon);
      expect(view.settingDescription, contains('нагадувати'));
      expect(view.facts.valueById('value'), '7 днів');
      expect(view.facts.valueById('default'), '7 днів');
      expect(view.facts.valueById('bounds'), 'від 0 до 90 днів');
      expect(
        view.facts.valueById('level'),
        startsWith('для кожної організації'),
      );
      expect(view.facts.valueById('state'), 'Діє типове значення');
      await view.press(LogicalKeyboardKey.arrowUp);
      expect(view.panel.title, _attachment);
      expect(view.panel.subtitle, 'Загальні');
      expect(view.facts.valueById('level'), 'для всієї бази');
    });

    testWidgets('F2 changes a setting from the keyboard: the editor shows the '
        'default and the bounds, Ctrl+Enter writes, the row and the panel '
        'show the change', (tester) async {
      final rpc = programSettingsRpc();
      final (app, view) = await _open(tester, rpc);
      await view.focusRow(_window);
      final dialog = await view.edit();
      expect(dialog.title, _window);
      expect(
        dialog,
        showsTextContaining('Типове: 60 днів. Межі: від 1 до 366 днів.'),
      );
      expect(dialog.field('value').text, '60');
      await dialog.field('value').enterText('5');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('settings.set'), {
        'code': 'cash.advance_report_window_days',
        'value': 5,
      });
      expect(app.screen.has(FormDialogHarness.kind), isFalse);
      expect(view.snack.message, '«$_window»: 5 днів');
      expect(view.cell(_window, 'Значення').text, '5 днів');
      expect(view.changedBadge(_window).label, 'Змінено для бази');
      expect(view.facts.valueById('state'), startsWith('Змінено'));
    });

    testWidgets('a value outside the bounds: the server\'s message under the '
        'field, the dialog stays with the typed value', (tester) async {
      final rpc = programSettingsRpc();
      final (app, view) = await _open(tester, rpc);
      await view.focusRow(_window);
      final dialog = await view.edit();
      await dialog.field('value').enterText('400');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(app.screen.has(FormDialogHarness.kind), isTrue);
      expect(dialog, showsText('значення 400 поза межами: від 1 до 366'));
      expect(dialog.field('value').text, '400');
      expect(view.cell(_window, 'Значення').text, '60 днів');
    });

    testWidgets('Del returns the default after the question; at the default '
        'it is off with the reason', (tester) async {
      final stored = {('cash.advance_report_window_days', ''): 5};
      final rpc = programSettingsRpc(stored: stored);
      final (_, view) = await _open(tester, rpc);
      await view.focusRow(_window);
      expect(view.resetButton.isEnabled, isTrue);
      final question = await view.reset();
      expect(question.message, 'Повернути «$_window» типове значення 60 днів?');
      await question.confirmButton.tap();
      expect(rpc.lastParams('settings.reset'), {
        'code': 'cash.advance_report_window_days',
      });
      expect(stored, isEmpty);
      expect(view.cell(_window, 'Значення').text, '60 днів');
      expect(view.cell(_window, 'Стан').text, 'Типове');
      expect(view.resetButton.isEnabled, isFalse);
      expect(
        view.resetButton.tooltip,
        'Діє типове значення — повертати нічого',
      );
    });

    testWidgets('typing in the search finds by the name and by the code; ↓ '
        'takes the keyboard into the list', (tester) async {
      final (_, view) = await _open(tester, programSettingsRpc());
      await view.search.search('авансових');
      expect(view.table.columnTexts('Налаштування'), [_window]);
      await view.search.search('attachment.max');
      expect(view.table.columnTexts('Налаштування'), [_attachment]);
      await view.press(LogicalKeyboardKey.arrowDown);
      expect(view.table.hasFocus, isTrue);
      await view.search.search('немає такого');
      expect(view.table.emptyText, 'Налаштувань не знайдено');
    });

    testWidgets('typing right in the table searches; Backspace and Esc '
        'undo it; the keyboard stays in the table', (tester) async {
      final (_, view) = await _open(tester, programSettingsRpc());
      await view.focusRow(_window);
      await view.keys.typeKeys('вкла');
      expect(view.search.text, 'вкла');
      expect(view.table.columnTexts('Налаштування'), [_attachment]);
      expect(view.table.hasFocus, isTrue);
      await view.press(LogicalKeyboardKey.backspace);
      expect(view.search.text, 'вкл');
      await view.press(LogicalKeyboardKey.escape);
      expect(view.search.text, isEmpty);
      expect(view.table.rowCount, programSettingDefs.length);
    });

    testWidgets('the item of a section opens the screen filtered by its '
        'module; «Усі модулі» shows every setting', (tester) async {
      final (_, view) = await _open(
        tester,
        programSettingsRpc(),
        location: '/settings?tab=program&module=payroll',
      );
      expect(view.module.value, 'Зарплата і кадри');
      expect(view.table.columnTexts('Налаштування'), [_horizon, _remind]);
      await view.module.choose('Усі модулі');
      expect(view.table.rowCount, programSettingDefs.length);
    });

    testWidgets('the card of an explanation opens the screen on the setting '
        'it names', (tester) async {
      final (_, view) = await _open(
        tester,
        programSettingsRpc(),
        location: AppRoutes.programSettingOf('cash.advance_report_window_days'),
      );
      expect(view.search.text, 'cash.advance_report_window_days');
      expect(view.table.columnTexts('Налаштування'), [_window]);
    });

    testWidgets('a list of days is typed with commas; a flag is a check box', (
      tester,
    ) async {
      final rpc = programSettingsRpc();
      final (_, view) = await _open(tester, rpc);
      await view.focusRow(_aging);
      var dialog = await view.edit();
      expect(dialog.field('value').text, '30, 60, 90');
      await dialog.field('value').enterText('15, 45');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('settings.set')['value'], [15, 45]);
      expect(view.cell(_aging, 'Значення').text, '15, 45 днів');

      await view.focusRow(_remind);
      dialog = await view.edit();
      expect(dialog.field('value').isChecked, isTrue);
      await dialog.field('value').toggle();
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('settings.set')['value'], false);
      expect(view.cell(_remind, 'Значення').text, 'ні');
    });

    testWidgets('a setting of the level of an organization: the value goes to '
        'the active organization or to the whole base; Del removes the value '
        'of the organization', (tester) async {
      final stored = <(String, String), Object?>{};
      final rpc = programSettingsRpc(stored: stored);
      final (_, view) = await _open(tester, rpc);
      await view.focusRow(_horizon);
      var dialog = await view.edit();
      expect(dialog.field('scope').text, startsWith('Для організації'));
      await dialog.field('value').enterText('14');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('settings.set'), {
        'code': 'hr.term_reminder_days',
        'value': 14,
        'org': orgId,
      });
      expect(view.changedBadge(_horizon).label, 'Змінено для організації');

      dialog = await view.edit();
      await dialog
          .field('scope')
          .choose('Для всієї бази (організації без свого значення)');
      await dialog.field('value').enterText('10');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('settings.set'), {
        'code': 'hr.term_reminder_days',
        'value': 10,
      });
      // The organization's own value still overrides the database value.
      expect(view.cell(_horizon, 'Значення').text, '14 днів');

      await (await view.reset()).confirmButton.tap();
      expect(rpc.lastParams('settings.reset'), {
        'code': 'hr.term_reminder_days',
        'org': orgId,
      });
      // Now the database value applies.
      expect(view.cell(_horizon, 'Значення').text, '10 днів');
      expect(view.changedBadge(_horizon).label, 'Змінено для бази');
    });

    testWidgets('a phone held on its side: the panel stands beside the list, '
        'which keeps the height of the screen', (tester) async {
      final (_, view) = await _open(tester, programSettingsRpc());
      tester.view.physicalSize = WindowSize.phoneLandscape;
      await tester.pumpAndSettle();
      expect(view.panel.rect.left, greaterThanOrEqualTo(view.table.rect.right));
      expect(view.list.rect.height, view.rect.height);
    });

    testWidgets('the list and the panel fill the window and follow a live '
        'resize: 1280×700 … 2560×1440', (tester) async {
      // The test font is wide: beside the whole menu the filters of the list
      // take two rows.
      final (app, view) = await _open(
        tester,
        programSettingsRpc(),
        foldedMenu: true,
      );
      await view.focusRow(_window);
      for (final size in const [
        Size(1280, 700),
        Size(1440, 900),
        Size(1920, 1080),
        Size(2560, 1440),
        Size(1280, 700),
      ]) {
        tester.view.physicalSize = size;
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull, reason: '$size');
        final area = view.rect;
        final table = view.table.rect;
        final panel = view.panel.rect;
        // The table on its sheet between the gutters of the page, the panel
        // under it to the bottom one.
        expect(table.left - area.left, DsPage.gutter, reason: '$size');
        expect(area.right - table.right, DsPage.gutter, reason: '$size');
        expect(panel.top, greaterThanOrEqualTo(table.bottom), reason: '$size');
        expect(area.bottom - panel.bottom, DsPage.gutter, reason: '$size');
        expect(area.right - panel.right, DsPage.gutter, reason: '$size');
        // The table takes the space the panel leaves, so a taller window shows
        // more rows.
        expect(table.height, greaterThan(area.height / 3), reason: '$size');
        expect(area.bottom, app.shell.pageRect.bottom, reason: '$size');
        expect(view.panel.title, _window, reason: '$size');
      }
    });

    testWidgets('without the right «Налаштування програми» the list is only '
        'read: the commands are off with the reason and the roles that give '
        'the right', (tester) async {
      final rpc = programSettingsRpc(canWrite: false);
      final (app, view) = await _open(tester, rpc);
      expect(view.readOnlyBadge.label, 'Лише перегляд');
      await view.focusRow(_window);
      expect(view.changeButton.isEnabled, isFalse);
      expect(view.changeButton.tooltip, contains('«Налаштування програми»'));
      expect(
        view.changeButton.tooltip,
        contains('«Головний бухгалтер», «Адміністратор»'),
      );
      expect(view.resetButton.isEnabled, isFalse);
      await view.press(LogicalKeyboardKey.f2);
      expect(app.screen.has(FormDialogHarness.kind), isFalse);
      expect(
        view.snack.message,
        contains('Немає права «Налаштування програми»'),
      );
      expect(rpc.count('settings.set'), 0);
      expect(rpc.lastParams('api.method'), {'name': 'settings.set'});
      expect(view.readOnlyBadge.tone, StatusTone.info);
    });
  });
}
