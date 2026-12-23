// A module's panel while the page address changes under it: the shell keeps the
// panel open, its content with what is typed and the keyboard in its field;
// every character typed between the changes is there. A loss seen on the web
// comes from the web engine with the semantics tree on (the route of the new
// page takes the DOM focus), not from the shell.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

const _journal = '/documents?type=trade.sales_invoice';

void main() {
  setUp(testPanelText.clear);

  testWidgets('П-1: the address changes twice while the person types in the '
      'panel: the panel stays open, every character is in its field, the '
      'keyboard stays there', (tester) async {
    final FakeRpc rpc = standardRpc()
      ..onValue('doc.list', page([invoiceJson()]))
      ..onValue('catalog.list', page(const []))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
    final app = await pumpApp(
      tester,
      rpc,
      location: _journal,
      modules: withTestPanel(),
    );
    final keys = app.shell.keys;
    await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, 'Скіль');
    expect(app.shell.docks.panelHasFocus, isTrue);
    Future<void> type(String text) async {
      for (final ch in text.split('')) {
        await keys.typeAtCaret(ch, settle: false);
        await tester.pump(const Duration(milliseconds: 40));
      }
    }

    app.router.go('/catalogs/counterparty');
    await type('ки кави на ');
    app.router.go(_journal);
    await type('складі зараз');
    await app.screen.settle();
    expect(app.location, _journal);
    expect(app.shell.docks.shownDock, 'test_panel');
    expect(testPanelText.text, 'Скільки кави на складі зараз');
    expect(app.shell.docks.panelHasFocus, isTrue);
  });
}
