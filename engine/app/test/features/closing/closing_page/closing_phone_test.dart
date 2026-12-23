// Proves that «Закриття періоду» works on a phone: the steps of the month are
// shown, not hidden past the edge, at 390 px and in landscape; the diagnostics
// are below them in the page's single scroll; the month tiles are not cut off;
// and a finger can reach and press a button that a module adds to the month
// (`closingPage.monthActions`). The module is made up for the test, because the
// page handles any addition this way.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/features/closing/closing_page/closing_page.dart';
import 'package:oblik/features/closing/closing_slots.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

var _pressed = 0;

final _module = ClientModule(
  'test_phone',
  label: 'Тестовий модуль',
  contributes: [
    closingPage.add(
      ClosingExtension(
        monthActions: (ctx) => [
          OutlinedButton(
            key: const Key('test-phone-check'),
            onPressed: () => _pressed++,
            child: Text('Звірка тестового модуля ${ctx.period.month}'),
          ),
        ],
      ),
    ),
  ],
);

Future<ClosingPageHarness> _open(WidgetTester tester, Size window) async {
  _pressed = 0;
  final app = await pumpApp(
    tester,
    closingRpc(),
    location: '/closing?period=2026-03',
    modules: [...clientModules, _module],
    window: window,
  );
  return app.harness(ClosingPageHarness.kind);
}

void main() {
  for (final (name, window) in [
    ('upright', WindowSize.phone),
    ('sideways', WindowSize.phoneLandscape),
  ]) {
    testWidgets('a phone $name: the steps of the month are shown, all of them, '
        'and the diagnostics of the step stand under them in one scroll', (
      tester,
    ) async {
      final closing = await _open(tester, window);
      final scroll = closing.byKey(
        WidgetHarness.kind,
        ClosingPage.phoneScrollKey,
      );
      expect(scroll, isShown);
      await closing.steps.ensureVisible();
      expect(closing.steps.rowCount, greaterThan(0));
      expect(closing.steps.rowsShown, closing.steps.rowCount);
      await closing.diagnosticsTitle.ensureVisible();
      expect(
        closing.diagnosticsTitle.rect.top,
        greaterThan(closing.steps.rect.top),
      );
      // A step selected shows its diagnostics under the steps (by its name: the
      // row is wider than the phone).
      final step = closing.steps
          .rowWithText('Нарахування амортизації')
          .cell('Крок');
      await step.ensureVisible();
      await step.tap();
      await closing.diagnosticsTitle.ensureVisible();
      expect(
        closing.diagnosticsTitle.value,
        contains('Нарахування амортизації'),
      );
    });
  }

  // The test font's glyphs are square and twice as wide as the real font's, so
  // whether the names are cut off can only be seen live. Here the test checks
  // that the tiles are never narrower than in a desktop window and that a phone
  // fits fewer in a row.
  testWidgets('a phone: the tiles of the months are fewer in a row, none '
      'narrower than on a desktop', (tester) async {
    final closing = await _open(tester, WindowSize.phone);
    final jan = closing.month('2026-01').rect;
    final feb = closing.month('2026-02').rect;
    final last = closing.month('2026-12').rect;
    expect(feb.top, jan.top);
    expect(last.top, greaterThan(jan.bottom));
    // The tile and its gap: 112 of a tile at the least (ClosingMonthGrid).
    expect(feb.left - jan.left, greaterThanOrEqualTo(112));
  });

  testWidgets('a phone: the button of a module for the month is reached and '
      'pressed by a finger', (tester) async {
    final closing = await _open(tester, WindowSize.phone);
    final button = closing.button(const Key('test-phone-check'));
    await button.ensureVisible();
    expect(button.label, 'Звірка тестового модуля 3');
    await button.touch();
    expect(_pressed, 1);
  });

  testWidgets('a tablet keeps the steps and the diagnostics side by side', (
    tester,
  ) async {
    final closing = await _open(tester, WindowSize.tabletLandscape);
    expect(
      closing.byKey(WidgetHarness.kind, ClosingPage.phoneScrollKey),
      isNotShown,
    );
    expect(closing.has(SplitPaneHarness.kind), isTrue);
  });
}
