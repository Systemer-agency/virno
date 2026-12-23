// Tests «⋮» → «Ввести на підставі» without a mouse: the menu opens from its
// button, ↓ reaches the submenu, → opens it and Enter takes the entry; every
// entry carries the identifier `action:<key>` for a harness and Playwright.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'based_on_harness.dart';

JsonMap _type(String code, String label) => {
  'code': code,
  'label': label,
  'labelPlural': label,
  'module': 'vat',
  'fields': <JsonMap>[],
  'tables': <JsonMap>[],
  'basedOn': ['trade.sales_invoice'],
  'postable': true,
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.documentTypes', [
    ...documentTypes,
    _type('vat.incoming_tax_invoice', 'Вхідна податкова накладна'),
  ])
  ..onValue('doc.get', invoiceJson(status: 'POSTED'))
  ..onValue('doc.movements.get', movementsJson)
  ..onValue('doc.basedOnOption.list', [
    {
      'type': 'vat.incoming_tax_invoice',
      'label': 'Вхідна податкова накладна',
      'available': true,
      'needsPost': false,
      'unique': true,
      'hint':
          'Повторна реєстрація тієї самої податкової накладної постачальника '
          'подвоїть податковий кредит (п. 198.6 ПКУ).',
    },
  ])
  ..onValue('doc.new', {
    'id': draftId,
    'type': 'vat.incoming_tax_invoice',
    'org': orgId,
    'number': '',
    'date': '2026-03-20',
    'status': 'DRAFT',
    'version': 0,
    'basedOn': invoiceId,
    'header': <String, Object?>{},
    'tables': <String, Object?>{},
    'totals': <String, Object?>{},
  });

void main() {
  testWidgets('⋮ → ↓ to «Ввести на підставі» → → → Enter, without a mouse', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await form.moreButton.focus();
    await form.keys.enter();
    final menu = BasedOnMenuHarness(tester);
    expect(menu.submenu, isShown);
    for (var i = 0; i < 8 && !menu.submenu.hasFocus; i++) {
      await form.keys.arrowDown();
    }
    expect(menu.submenu.hasFocus, isTrue);
    await form.keys.arrowRight();
    final entry = menu.option('vat.incoming_tax_invoice');
    expect(entry, isShown);
    expect(entry.hasFocus, isTrue);
    await form.keys.enter();
    expect(rpc.lastParams('doc.new')['type'], 'vat.incoming_tax_invoice');
  });

  testWidgets('the entries of ⋮ have their semantic identifiers', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final menu = await app.documentForm.openBasedOn();
    expect(menu.option('vat.incoming_tax_invoice'), isShown);
    for (final id in [
      'action:doc-based-on',
      'action:based-on-vat.incoming_tax_invoice',
      'action:doc-help',
      'action:open-panel-movements',
      'action:open-panel-related',
      'action:open-panel-versions',
    ]) {
      expect(app.screen.hasId(id), isTrue, reason: id);
    }
  });
}
