// Tests «Комісії» of «Списання з банківського рахунку» (Положення НБУ № 216,
// п. 14 пп. 9): a field of the metadata with
// `visibleWhen foreignHolder = true`. The form shows it only for a payment from
// an account in a foreign currency (the flag `foreignHolder` is hidden and set
// by the server); a hryvnia payment and a document saved before the flag have
// no such field.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// The two fields as `meta.documentTypes` of the server describes them
/// (`mod-cash` `cash.bank_payment::model`, `money_common::model::MoneyTail`).
final _meta = <String, Object?>{
  ...salesInvoiceMeta,
  'fields': [
    ...asJsonList(salesInvoiceMeta['fields']),
    {
      'name': 'foreignHolder',
      'label': 'Рахунок (каса) у валюті',
      'kind': 'BOOL',
      'readOnly': true,
      'hidden': true,
    },
    {
      'name': 'charges',
      'label': 'Комісії',
      'kind': 'ENUM',
      'required': false,
      'readOnly': false,
      'enumValues': [
        {'value': 'DEBT', 'label': 'DEBT — за рахунок платника'},
        {'value': 'CRED', 'label': 'CRED — за рахунок отримувача'},
        {'value': 'SHAR', 'label': 'SHAR — платника та отримувача'},
      ],
      'visibleWhen': {
        'field': 'foreignHolder',
        'in': ['true'],
      },
      'facet': 'Платіжна інструкція',
    },
  ],
};

FakeRpc _rpc(JsonMap header) {
  final d = invoiceJson();
  return standardRpc()
    ..onValue('meta.documentTypes', [_meta])
    ..onValue('doc.get', {
      ...d,
      'header': {...asJsonMap(d['header']), ...header},
    })
    ..onValue('doc.movements.get', movementsJson);
}

Future<DocumentFormHarness> _open(WidgetTester tester, JsonMap header) async {
  final app = await pumpApp(
    tester,
    _rpc(header),
    location: '/documents/$invoiceId',
  );
  return app.harness(DocumentFormHarness.kind);
}

void main() {
  testWidgets('a payment from a currency account has «Комісії»', (
    tester,
  ) async {
    final form = await _open(tester, {
      'foreignHolder': true,
      'charges': 'SHAR',
    });
    expect(form.field('charges').exists, isTrue);
    expect(form.field('charges').text, 'SHAR — платника та отримувача');
  });

  testWidgets('a hryvnia payment has not', (tester) async {
    final form = await _open(tester, {'foreignHolder': false});
    expect(form.field('charges').exists, isFalse);
    expect(form.field('counterparty').exists, isTrue);
  });

  testWidgets('nor a document saved before the flag', (tester) async {
    final form = await _open(tester, const {});
    expect(form.field('charges').exists, isFalse);
  });
}
