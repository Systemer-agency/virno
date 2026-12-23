// Tests choosing the theme from the top bar: «Тема» in «⋮», at any width, opens
// a list of every theme by name with a check at the current one (no colour
// samples), in a window on a desktop and a bottom sheet on a phone; also covers
// the keyboard.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/theme_variant.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'theme_picker_harness.dart';

const _store = {'session.period': '2026-03', 'ui.theme': 'chekchek'};

final _labels = [for (final t in DsThemes.all) t.label];

void main() {
  testWidgets('a desktop: no button «Тема» on the bar; «⋮ → Тема» lists '
      'every theme by name, the current one checked; a click applies and '
      'keeps it', (tester) async {
    final app = await pumpApp(tester, standardRpc(), store: _store);
    final shell = app.shell;
    expect(shell.topBar.buttonNames, isNot(contains('Тема')));
    final list = await shell.openThemes();
    expect(app.screen.first(AppSheetHarness.kind).title, 'Тема');
    expect(list.labels, _labels);
    expect(list.checked, ['chekchek']);
    // «chek chek» is the logo word in one line, in the text colour of its entry
    // (for the current one, the selection accent); the other names are plain
    // text.
    expect(list.wordmarks, ['chekchek']);
    expect(
      list.wordmarkOf('chekchek').color,
      AppThemeVariant.chekchek.spec.scheme.primary,
    );
    expect(list.spokenOf('chekchek'), 'chekchek');

    await list.choose('Каламар');
    expect(list.isOpen, isFalse);
    expect(app.store.getString('ui.theme'), 'inkwell');
    expect(app.screen.has(AppSheetHarness.kind), isFalse);
    // Opened again: on the new current theme.
    final again = await shell.openThemes();
    expect(again.checked, ['Каламар']);
  });

  testWidgets('the keyboard: the list opens on the current theme, ↓ and '
      'Enter choose the next one, Esc closes without a change', (tester) async {
    final app = await pumpApp(tester, standardRpc(), store: _store);
    final shell = app.shell;
    var list = await shell.openThemes();
    await list.press(LogicalKeyboardKey.escape);
    expect(list.isOpen, isFalse);
    expect(app.store.getString('ui.theme'), 'chekchek');

    list = await shell.openThemes();
    await list.press(LogicalKeyboardKey.arrowDown);
    await list.press(LogicalKeyboardKey.enter);
    expect(list.isOpen, isFalse);
    expect(app.store.getString('ui.theme'), AppThemeVariant.values[1].name);
  });

  testWidgets('the field of «Налаштування → Інтерфейс» from the keyboard: '
      'Enter opens the list on the current theme, ↓ and Enter choose the next '
      'one, Esc closes without a change', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      store: _store,
      location: AppRoutes.interfaceSettings,
    );
    final ThemePickerHarness field = app.screen.byKey(
      ThemePickerHarness.kind,
      const Key('pref-theme'),
    );
    expect(field.selectedLabel, 'chekchek');
    await field.focus();
    await field.press(LogicalKeyboardKey.enter);
    final list = ThemeListHarness(tester);
    expect(list.checked, ['chekchek']);
    expect(list.wordmarks, ['chekchek']);
    expect(list.spokenOf('chekchek'), 'chekchek');
    await field.press(LogicalKeyboardKey.escape);
    expect(list.isOpen, isFalse);
    expect(app.store.getString('ui.theme'), 'chekchek');

    await field.focus();
    await field.press(LogicalKeyboardKey.enter);
    await field.press(LogicalKeyboardKey.arrowDown);
    await field.press(LogicalKeyboardKey.enter);
    expect(list.isOpen, isFalse);
    expect(app.store.getString('ui.theme'), AppThemeVariant.values[1].name);
    expect(field.accent, AppThemeVariant.values[1].spec.scheme.primary);
  });

  testWidgets('a phone: «Тема» of «⋮» opens the same list as a bottom sheet; '
      'a tap applies the theme and closes it', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      store: _store,
      window: WindowSize.phone,
    );
    final shell = app.shell;
    expect(shell.topBar.buttonNames, isNot(contains('Тема')));
    final menu = await shell.openAppMenu();
    expect(menu.labels, contains('Тема'));
    await menu.choose(const Key('app-menu-theme'));
    final list = ThemeListHarness(tester);
    expect(app.screen.first(AppSheetHarness.kind).title, 'Тема');
    expect(list.labels, _labels);
    expect(list.checked, ['chekchek']);
    await list.choose('Каламар');
    expect(app.screen.has(AppSheetHarness.kind), isFalse);
    expect(app.store.getString('ui.theme'), 'inkwell');
  });
}
