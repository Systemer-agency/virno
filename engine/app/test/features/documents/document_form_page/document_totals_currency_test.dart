// Tests the totals strip under the form of a money document in a foreign
// currency. The totals of a document are in its currency (`total`, `vat`),
// which the server names in the document's `currency`
// (`engine::fx::document_currency`: the currency of the cash desk or bank
// account of a money document), and the hryvnia values (`amountUah`, `vatUah`)
// have no currency code.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// A receipt of 1 200,00 USD with VAT 20 % into a foreign currency account at
/// 41,25: 1 200 × 41,25 = 49 500,00 грн; VAT 1 200 / 6 = 200,00 USD, in
/// hryvnias 49 500 / 6 = 8 250,00.
FakeRpc _rpc({String? currency}) => standardRpc()
  ..onValue('doc.get', {
    'id': paymentId,
    'type': 'cash.bank_receipt',
    'org': orgId,
    'number': 'НБ-000004',
    'date': '2026-03-10',
    'status': 'DRAFT',
    'version': 1,
    'currency': ?currency,
    'header': {
      'counterparty': alphaId,
      r'counterparty$': 'ТОВ «Альфа»',
      'amount': '1200.00',
      'foreignHolder': true,
      'rate': '41.2500',
      'amountUah': '49500.00',
    },
    'tables': <String, Object?>{},
    'totals': {
      'total': '1200.00',
      'vat': '200.00',
      'vatUah': '8250.00',
      'amountUah': '49500.00',
    },
  });

void main() {
  testWidgets('a money document in dollars shows its totals with «USD»', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(currency: 'USD'),
      location: '/documents/$paymentId',
    );
    final form = app.documentForm;
    expect(form.total('total'), '1\u00a0200,00 USD');
    expect(form.total('vat'), '200,00 USD');
    // The hryvnia values of the amount and the VAT have no currency code.
    expect(form.total('amountUah'), '49\u00a0500,00');
    expect(form.total('vatUah'), '8\u00a0250,00');
  });

  testWidgets('a money document in hryvnias shows its totals without a code', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$paymentId',
    );
    expect(app.documentForm.total('total'), '1\u00a0200,00');
  });
}
