import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_help.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'help_page_harness.dart';

/// The capability pages of the server: the document is described on the
/// page «Продаж» under `{#doc-trade.sales_invoice}`; «Головне» does not have it.
FakeHelpSource _help() => FakeHelpSource({
  'main':
      '---\nid: main\ntitle: Головне\nsection: main\norder: 20\n---\n'
      '## Призначення\n\nТекст.\n',
  'sales':
      '---\nid: sales\ntitle: Продаж\nsection: sales\norder: 30\n'
      'modules: [trade]\n---\n'
      '## Документи\n\n'
      '### Реалізація товарів і послуг {#doc-trade.sales_invoice}\n\nОпис.\n\n'
      '## Звіти\n\nОпис звітів.\n',
});

void main() {
  testWidgets('«Довідка про документ» of the form opens the page with the '
      'anchor of the document type', (tester) async {
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      help: _help(),
    );
    final menu = await app.documentForm.openMore();
    expect(menu, showsText('Довідка про документ (F1)'));
    expect(menu.item(const Key('doc-help')).label, 'Довідка про документ (F1)');
    await menu.choose(const Key('doc-help'));
    expect(app.location, startsWith('/help/sales'));
    expect(
      Uri.parse(app.location).queryParameters['anchor'],
      'doc-trade.sales_invoice',
    );
    expect(
      app.harness(HelpPageHarness.kind),
      showsText('Реалізація товарів і послуг', times: null),
    );
  });

  testWidgets('F1 on a saved document (no type in the address) opens the '
      'same anchor', (tester) async {
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      help: _help(),
    );
    await app.screen.keys.help();
    expect(app.location, startsWith('/help/sales'));
    expect(
      Uri.parse(app.location).queryParameters['anchor'],
      'doc-trade.sales_invoice',
    );
  });

  testWidgets('an anchor without a page opens the page that has it', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help?anchor=doc-trade.sales_invoice&section=main',
      help: _help(),
    );
    expect(app.location, startsWith('/help/sales'));
    expect(app.harness(HelpPageHarness.kind), showsText('Продаж', times: null));
  });
}
