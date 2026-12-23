import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  // `go('/reports/trial_balance')` builds «Звіти» under the report; the
  // list focused its table when its data came and took the keys of the
  // report (PageFrame keeps the focus on the current page).
  testWidgets(
    'a report opened from Ctrl+K is formed by Ctrl+Enter at once, and after Tab too',
    (tester) async {
      final rpc = standardRpc();
      final app = await pumpApp(tester, rpc);
      var palette = await app.shell.openPalette();
      await palette.search('оборотно');
      await palette.runSelected();
      expect(app.location, '/reports/trial_balance');
      final runs = rpc.count('report.run');
      await app.report.generate();
      expect(rpc.count('report.run'), runs + 1);

      // Repeats the same from another page, with Tab before Ctrl+Enter.
      palette = await app.shell.openPalette();
      await palette.search('картка рахунку');
      await palette.runSelected();
      expect(app.location, '/reports/account_card');
      final before = rpc.count('report.run');
      await app.report.keys.tab();
      await app.report.generate();
      expect(rpc.count('report.run'), greaterThan(before));
    },
  );

  // Ctrl+K from a field with text, then Esc («Повернення з діалогу»): the
  // keyboard must not come back with all the text selected (a single-line field
  // on the web and the desktop selects all its text on every focus), or the
  // next letter replaces it.
  testWidgets('Ctrl+K from a field and Esc: the caret is where it was, the '
      'next letter goes in there', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    final app = await pumpApp(
      tester,
      standardRpc()..on('catalog.get', (_) => counterparties.first),
      location: '/catalogs/counterparty/$alphaId',
    );
    final name = app.screen.field('edrpou');
    final before = name.text;
    expect(before.length, greaterThan(2));
    await name.focus();
    await name.keys.end();
    await name.keys.press(LogicalKeyboardKey.arrowLeft);
    await name.keys.press(LogicalKeyboardKey.arrowLeft);
    final palette = await app.shell.openPalette();
    await palette.close();
    expect(app.shell.palette, isNotShown);
    await name.keys.typeAtCaret('7');
    final at = before.length - 2;
    expect(name.text, '${before.substring(0, at)}7${before.substring(at)}');
    debugDefaultTargetPlatformOverride = null;
  });

  // With semantics on, a focusable Focus of the shell itself would be a node
  // over the whole window: a click on an option of an open list would give it
  // the DOM focus, and Ctrl+Enter of a card would go above the card's keys.
  testWidgets('the shell is not a focusable node of the semantics tree', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final app = await pumpApp(tester, standardRpc());
    expect(app.shell.focusableShellNodes, isEmpty);
    semantics.dispose();
  });
}
