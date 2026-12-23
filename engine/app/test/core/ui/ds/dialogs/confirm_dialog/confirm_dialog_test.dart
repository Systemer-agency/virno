import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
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

/// The widget with [key] itself.
WidgetHarness _keyed(WidgetTester tester, Key key) =>
    ScreenHarness(tester).byKey(WidgetHarness.kind, key);

void main() {
  group('showConfirmDialog', () {
    Future<void> confirm(WidgetTester tester, {bool destructive = false}) =>
        _open(
          tester,
          showConfirmDialog(
            _context(tester),
            key: const Key('c'),
            title: 'Видалити?',
            message: 'Пояснення',
            confirmLabel: 'Видалити',
            confirmKey: const Key('ok'),
            cancelKey: const Key('cancel'),
            destructive: destructive,
          ),
        );

    testWidgets('Enter confirms (the confirm button has the focus)', (
      tester,
    ) async {
      await _pump(tester);
      await confirm(tester);
      expect(
        _keyed(tester, const Key('ok')).widgetAs<Widget>(),
        isA<FilledButton>(),
      );
      await HarnessKeyboard(tester).enter();
      expect(_answer, true);
    });

    testWidgets('Esc and «Скасувати» refuse', (tester) async {
      await _pump(tester);
      await confirm(tester);
      await HarnessKeyboard(tester).escape();
      expect(_answer, false);
      await confirm(tester);
      await ScreenHarness(tester).confirmDialog.cancel();
      expect(_answer, false);
    });

    testWidgets('destructive: «Скасувати» has the focus — Enter refuses; '
        'Tab reaches the red button', (tester) async {
      await _pump(tester);
      await confirm(tester, destructive: true);
      final cancel = ScreenHarness(tester).button(const Key('cancel'));
      expect(cancel.look, ButtonLook.text);
      expect(cancel.hasAutofocus, isTrue);
      await HarnessKeyboard(tester).enter();
      expect(_answer, false);
      await confirm(tester, destructive: true);
      await HarnessKeyboard(tester).tab();
      await HarnessKeyboard(tester).enter();
      expect(_answer, true);
      await confirm(tester, destructive: true);
      await HarnessKeyboard(tester).arrowRight();
      await HarnessKeyboard(tester).enter();
      expect(_answer, true);
    });

    testWidgets('destructive: the confirm button is a DangerButton in the '
        'error colours', (tester) async {
      await _pump(tester);
      await confirm(tester, destructive: true);
      expect(ScreenHarness(tester).count(DangerButtonHarness.kind), 1);
      final button = _keyed(tester, const Key('ok')).widgetAs<FilledButton>();
      final scheme = AppTheme.of().colorScheme;
      expect(button.style?.backgroundColor?.resolve({}), scheme.error);
    });
  });
}
