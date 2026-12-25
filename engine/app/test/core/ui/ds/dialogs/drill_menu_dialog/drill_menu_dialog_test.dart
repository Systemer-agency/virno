import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// The answer of the last dialog opened by [_open]; `#open` while it is
/// still on screen.
Object? _answer;

Future<void> _pump(
  WidgetTester tester, {
  Size window = const Size(1600, 1000),
  bool web = false,
}) {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  _answer = null;
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      // The web maps the arrows to scrolling.
      shortcuts: web
          ? {
              ...WidgetsApp.defaultShortcuts,
              const SingleActivator(LogicalKeyboardKey.arrowUp):
                  const ScrollIntent(direction: AxisDirection.up),
              const SingleActivator(LogicalKeyboardKey.arrowDown):
                  const ScrollIntent(direction: AxisDirection.down),
            }
          : null,
      home: const Scaffold(body: SizedBox.expand()),
    ),
  );
}

BuildContext _context(WidgetTester tester) =>
    ScreenHarness(tester).first(WidgetHarness.ofType<Scaffold>()).element;

/// Opens [future] (a `show…` call) and keeps its answer in [_answer].
Future<void> _open<T>(WidgetTester tester, Future<T?> future) async {
  _answer = #open;
  future.then((v) => _answer = v).ignore();
  await tester.pumpAndSettle();
}

Future<void> _show(WidgetTester tester, WidgetBuilder builder) =>
    _open(tester, showAppDialog<Object>(_context(tester), builder: builder));

/// The widget with [key] itself.
WidgetHarness _keyed(WidgetTester tester, Key key) =>
    ScreenHarness(tester).byKey(WidgetHarness.kind, key);

void main() {
  group('DrillMenuDialog', () {
    Future<void> menu(WidgetTester tester) => _show(
      tester,
      (_) => const DrillMenuDialog<int>(
        key: Key('m'),
        title: 'Відкрити',
        options: [
          DrillMenuOption(key: Key('o0'), value: 0, label: 'Документ'),
          DrillMenuOption(
            key: Key('o1'),
            value: 1,
            label: 'Контрагент',
            selected: true,
          ),
        ],
        sections: [
          (
            'Звіти',
            [
              DrillMenuOption(
                key: Key('o2'),
                value: 2,
                label: 'Картка рахунку',
              ),
            ],
          ),
        ],
      ),
    );

    testWidgets('the current entry has the focus: Enter keeps it, ↓ Enter '
        'takes the next one', (tester) async {
      await _pump(tester);
      await menu(tester);
      final screen = ScreenHarness(tester);
      expect(screen, showsText('Звіти'));
      expect(screen.drillMenu.headings, ['Звіти']);
      final heading = screen.drillMenu.first(DrillMenuHeadingHarness.kind);
      expect(heading.text, 'Звіти');
      expect(heading.color, Theme.of(heading.element).colorScheme.primary);
      final checks = screen
          .all(WidgetHarness.ofType<Icon>())
          .where((i) => i.widgetAs<Icon>().icon == DsIcons.tick);
      expect(checks, hasLength(1));
      expect(screen.drillMenu.selectedLabel, 'Контрагент');
      await HarnessKeyboard(tester).enter();
      expect(_answer, 1);
      await menu(tester);
      await HarnessKeyboard(tester).arrowDown();
      await HarnessKeyboard(tester).enter();
      expect(_answer, 2);
    });

    testWidgets('the arrows move between the entries on the web too', (
      tester,
    ) async {
      await _pump(tester, web: true);
      await menu(tester);
      await HarnessKeyboard(tester).arrowUp();
      await HarnessKeyboard(tester).enter();
      expect(_answer, 0);
    });

    testWidgets('a click chooses, Esc closes with null', (tester) async {
      await _pump(tester);
      await menu(tester);
      await _keyed(tester, const Key('o0')).tap();
      expect(_answer, 0);
      await menu(tester);
      final screen = ScreenHarness(tester);
      expect(screen.count(DrillMenuDialogHarness.kind), 1);
      await HarnessKeyboard(tester).escape();
      expect(_answer, isNull);
      expect(screen.count(DrillMenuDialogHarness.kind), 0);
    });
  });
}
