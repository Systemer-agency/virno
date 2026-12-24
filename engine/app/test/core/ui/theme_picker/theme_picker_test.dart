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

const _store = {'session.period': '2026-03', 'ui.theme': 'virno'};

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
    expect(list.checked, ['virno']);
    // «virno» is the logo word in one line, in the text colour of its entry
    // (for the current one, the selection accent); the other names are plain
    // text.
    expect(list.wordmarks, ['virno']);
    expect(
      list.wordmarkOf('virno').color,
      AppThemeVariant.virno.spec.scheme.primary,
    );
    expect(list.spokenOf('virno'), 'virno');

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
    expect(app.store.getString('ui.theme'), 'virno');

    list = await shell.openThemes();
    await list.press(LogicalKeyboardKey.arrowDown);
    await list.press(LogicalKeyboardKey.enter);
    expect(list.isOpen, isFalse);
    expect(app.store.getString('ui.theme'), AppThemeVariant.values[1].name);
  });

  testWidgets('the cards of «Налаштування → Інтерфейс»: every theme by name, '
      'the current one marked; a click applies and keeps it', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      store: _store,
      location: AppRoutes.interfaceSettings,
    );
    final picker = app.screen.byKey(
      ThemePickerHarness.kind,
      const Key('pref-theme'),
    );
    expect(picker.labels, _labels);
    expect(picker.selectedLabel, 'virno');
    // The cards stand in one line, one size.
    expect({for (final c in picker.cards) c.rect.top}, hasLength(1));
    expect({for (final c in picker.cards) c.size}, hasLength(1));
    await picker.select('Каламар');
    expect(picker.selectedLabel, 'Каламар');
    expect(picker.accent, AppThemeVariant.inkwell.spec.scheme.primary);
    expect(app.store.getString('ui.theme'), 'inkwell');
  });

  testWidgets('the cards from the keyboard: ← and → move between them, Enter '
      'chooses', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      store: _store,
      location: AppRoutes.interfaceSettings,
    );
    final picker = app.screen.byKey(
      ThemePickerHarness.kind,
      const Key('pref-theme'),
    );
    await picker.card('virno').focus();
    await picker.press(LogicalKeyboardKey.arrowRight);
    await picker.press(LogicalKeyboardKey.arrowRight);
    expect(picker.focusedLabel, _labels[2]);
    await picker.press(LogicalKeyboardKey.arrowLeft);
    expect(picker.focusedLabel, _labels[1]);
    expect(picker.selectedLabel, 'virno');
    await picker.press(LogicalKeyboardKey.enter);
    expect(picker.selectedLabel, _labels[1]);
    expect(app.store.getString('ui.theme'), AppThemeVariant.values[1].name);
    expect(picker.accent, AppThemeVariant.values[1].spec.scheme.primary);
  });

  testWidgets('on a phone the cards stand two in a line', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      store: _store,
      location: AppRoutes.interfaceSettings,
      window: WindowSize.phone,
    );
    final cards = app.screen
        .byKey(ThemePickerHarness.kind, const Key('pref-theme'))
        .cards;
    expect(cards[1].rect.top, cards[0].rect.top);
    expect(cards[2].rect.top, greaterThan(cards[0].rect.bottom));
    expect(cards[3].rect.top, cards[2].rect.top);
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
    expect(list.checked, ['virno']);
    await list.choose('Каламар');
    expect(app.screen.has(AppSheetHarness.kind), isFalse);
    expect(app.store.getString('ui.theme'), 'inkwell');
  });
}
