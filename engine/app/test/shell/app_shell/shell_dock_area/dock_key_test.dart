// A key of a dock action (`DockKey`, the voice question of a panel): from
// anywhere in the shell (a journal, a form, a dialog) the panel opens (or, if
// already open, takes the keyboard) and the action runs. It never closes the
// panel, also works by the place of its letter in a Cyrillic layout, and a
// password field keeps the key. The module is «Тестова панель»
// (test/support/test_panel_module.dart): Alt+Shift+J.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/modules/slot.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
  ..onValue('doc.new', invoiceJson(id: null));

Future<TestApp> _pump(
  WidgetTester tester, {
  Size window = const Size(1440, 900),
  String location = '/',
  List<Contribution> extra = const [],
}) => pumpApp(
  tester,
  _rpc(),
  location: location,
  window: window,
  store: const {'session.period': '2026-03'},
  modules: withTestPanel(extra: extra),
);

void main() {
  setUp(() {
    testPanelText.clear();
    testPanelKeyRuns = 0;
  });

  testWidgets('from a form with the panel closed: the panel opens with the '
      'keyboard in it and the action runs once; Esc — the keyboard back in '
      'the field, as it was', (tester) async {
    final app = await _pump(
      tester,
      location: '/documents/new/trade.sales_invoice',
    );
    final form = app.documentForm;
    await form.comment.focus();
    await form.comment.typeText('коментар');
    await app.shell.keys.altShift(LogicalKeyboardKey.keyJ);
    final docks = app.shell.docks;
    expect(docks.shownDock, 'test_panel');
    expect(docks.panelHasFocus, isTrue);
    expect(testPanelKeyRuns, 1);
    await app.shell.keys.escape();
    expect(app.documentForm.comment.hasFocus, isTrue);
    expect(app.documentForm.comment.text, 'коментар');
  });

  testWidgets('from a journal with the panel open beside it: the keyboard '
      'goes into the panel, the panel stays open; the key again (the focus '
      'in the panel) runs again and never closes it', (tester) async {
    final app = await _pump(
      tester,
      location: '/documents?type=trade.sales_invoice',
    );
    await app.shell.topBarAction('test_panel').tap();
    await app.journal.focus();
    final docks = app.shell.docks;
    expect(docks.panelHasFocus, isFalse);
    await app.shell.keys.altShift(LogicalKeyboardKey.keyJ);
    expect(docks.shownDock, 'test_panel');
    expect(docks.panelHasFocus, isTrue);
    expect(testPanelKeyRuns, 1);
    await app.shell.keys.altShift(LogicalKeyboardKey.keyJ);
    expect(docks.shownDock, 'test_panel');
    expect(testPanelKeyRuns, 2);
  });

  testWidgets('by its place in the Ukrainian layout («о» on J)', (
    tester,
  ) async {
    final app = await _pump(tester);
    await app.shell.keys.altShiftByPlace(PhysicalKeyboardKey.keyJ, 'О');
    expect(app.shell.docks.shownDock, 'test_panel');
    expect(testPanelKeyRuns, 1);
  });

  testWidgets('over a dialog (the palette): the panel over the dialog and '
      'the action; Esc — the dialog as it was', (tester) async {
    final app = await _pump(tester);
    final palette = await app.shell.openPalette();
    await palette.query.typeText('звіт');
    final docks = app.shell.docks;
    await app.shell.keys.altShift(LogicalKeyboardKey.keyJ);
    expect(docks.overDialogPanel('test_panel').exists, isTrue);
    expect(testPanelKeyRuns, 1);
    await app.shell.keys.escape();
    expect(docks.overDialogPanel('test_panel').exists, isFalse);
    expect(palette.query.text, 'звіт');
  });

  testWidgets('the key of the dock itself closes the panel the key of its '
      'action opened', (tester) async {
    final app = await _pump(tester);
    await app.shell.keys.altShift(LogicalKeyboardKey.keyJ);
    await app.shell.keys.ctrlShift(LogicalKeyboardKey.keyL);
    expect(app.shell.docks.shownDock, isNull);
    expect(testPanelKeyRuns, 1);
  });

  for (final (name, key) in [
    ('the key of the dock', LogicalKeyboardKey.keyL),
    ('the key of its action', LogicalKeyboardKey.keyJ),
  ]) {
    testWidgets('the palette opened from a field of a form, the panel over it '
        'by $name and closed by Esc: Esc then closes the palette and the '
        'keyboard is back in the field, as without the panel', (tester) async {
      final app = await _pump(
        tester,
        location: '/documents/new/trade.sales_invoice',
      );
      await app.documentForm.comment.focus();
      await app.documentForm.comment.typeText('коментар');
      final palette = await app.shell.openPalette();
      await palette.query.typeText('звіт');
      if (key == LogicalKeyboardKey.keyL) {
        await app.shell.keys.ctrlShift(key);
      } else {
        await app.shell.keys.altShift(key);
      }
      expect(app.shell.docks.overDialogPanel('test_panel').exists, isTrue);
      await app.shell.keys.escape();
      expect(palette.query.hasFocus, isTrue);
      expect(palette.query.text, 'звіт');
      await app.shell.keys.escape();
      expect(app.documentForm.comment.hasFocus, isTrue);
      expect(app.documentForm.comment.text, 'коментар');
    });
  }
}
