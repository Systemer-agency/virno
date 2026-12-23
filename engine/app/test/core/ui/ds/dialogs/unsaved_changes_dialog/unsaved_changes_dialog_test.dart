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
  group('showUnsavedChangesDialog', () {
    Future<void> ask(WidgetTester tester, {bool canSave = true}) => _open(
      tester,
      showUnsavedChangesDialog(
        _context(tester),
        title: 'Закрити документ?',
        message: 'Зміни не записано.',
        canSave: canSave,
        keyPrefix: 'leave',
      ),
    );

    testWidgets('Enter saves, the buttons stand stay → discard → save', (
      tester,
    ) async {
      await _pump(tester);
      await ask(tester);
      expect(_keyed(tester, const Key('leave-dialog')), isShown);
      expect(ScreenHarness(tester).unsavedDialog(prefix: 'leave'), isShown);
      final x = [
        for (final k in ['stay', 'discard', 'save'])
          _keyed(tester, Key('leave-$k')).rect.left,
      ];
      expect(x, orderedEquals([...x]..sort()));
      await HarnessKeyboard(tester).enter();
      expect(_answer, UnsavedChoice.save);
    });

    testWidgets('Esc and «Продовжити редагування» stay; «Закрити без запису» '
        'discards', (tester) async {
      await _pump(tester);
      await ask(tester);
      await HarnessKeyboard(tester).escape();
      expect(_answer, isNull);
      await ask(tester);
      await ScreenHarness(tester).unsavedDialog(prefix: 'leave').stay();
      expect(_answer, isNull);
      await ask(tester);
      await ScreenHarness(tester).unsavedDialog(prefix: 'leave').discard();
      expect(_answer, UnsavedChoice.discard);
    });

    testWidgets('Ctrl+S saves', (tester) async {
      await _pump(tester);
      await ask(tester);
      await HarnessKeyboard(tester).save();
      expect(_answer, UnsavedChoice.save);
      expect(_keyed(tester, const Key('leave-dialog')), isNotShown);
    });

    testWidgets('a locked document: Ctrl+S keeps the question', (tester) async {
      await _pump(tester);
      await ask(tester, canSave: false);
      await HarnessKeyboard(tester).save();
      expect(_answer, #open);
      expect(_keyed(tester, const Key('leave-dialog')), isShown);
    });

    testWidgets('a locked document: the keyboard starts on «Продовжити '
        'редагування», Enter stays, Tab reaches «Закрити без запису»', (
      tester,
    ) async {
      await _pump(tester);
      await ask(tester, canSave: false);
      final dialog = ScreenHarness(tester).unsavedDialog(prefix: 'leave');
      expect(dialog.stayButton.hasFocus, isTrue);
      await HarnessKeyboard(tester).enter();
      expect(_answer, isNull);
      await ask(tester, canSave: false);
      await HarnessKeyboard(tester).tab();
      expect(dialog.discardButton.hasFocus, isTrue);
      await HarnessKeyboard(tester).enter();
      expect(_answer, UnsavedChoice.discard);
    });

    testWidgets('a locked document offers no save', (tester) async {
      await _pump(tester);
      await ask(tester, canSave: false);
      expect(_keyed(tester, const Key('leave-save')), isNotShown);
      expect(_keyed(tester, const Key('leave-discard')), isShown);
    });
  });
}
