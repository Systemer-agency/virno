// Tests a money document, where the same «Контрагент» is a supplier, a buyer or
// the Treasury depending on the operation (`x-party.roleByOperation`). The form
// labels the field by the role of the instance that the server sends
// (`counterparty$role$`) and follows the response to a change of the operation;
// a field with a declared role, and an older server, keep the label of the
// model.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _roles = {'SUPPLIER_PAYMENT': 'SUPPLIER', 'CUSTOMER_REFUND': 'BUYER'};
const _roleLabels = {'SUPPLIER': 'Постачальник', 'BUYER': 'Покупець'};

JsonMap _meta({JsonMap? party}) => {
  ...salesInvoiceMeta,
  'fields': [
    {
      'name': 'operation',
      'label': 'Операція',
      'kind': 'ENUM',
      'enumValues': [
        {'value': 'SUPPLIER_PAYMENT', 'label': 'Оплата постачальнику'},
        {'value': 'CUSTOMER_REFUND', 'label': 'Повернення покупцю'},
      ],
    },
    for (final f in asJsonList(salesInvoiceMeta['fields']))
      if (asJsonMap(f)['name'] == 'counterparty')
        {...asJsonMap(f), 'party': ?party}
      else
        f,
  ],
};

/// A server that sends party roles: the role of the counterparty by the
/// operation of the document it is asked about.
JsonMap _withRole(JsonMap doc, {bool roles = true}) {
  final header = asJsonMap(doc['header']);
  final role = _roles[header['operation']];
  return {
    ...doc,
    'header': {
      ...header,
      if (roles) r'counterparty$role': role,
      if (roles) r'counterparty$role$': _roleLabels[role],
    },
  };
}

FakeRpc _rpc({JsonMap? party, bool roles = true}) {
  final d = invoiceJson();
  final doc = {
    ...d,
    'header': {...asJsonMap(d['header']), 'operation': 'SUPPLIER_PAYMENT'},
  };
  return standardRpc()
    ..onValue('meta.documentTypes', [_meta(party: party)])
    ..onValue('doc.get', _withRole(doc, roles: roles))
    ..onValue('doc.movements.get', movementsJson)
    ..on(
      'doc.recalculate',
      (p) => _withRole(recalcInvoice(asJsonMap(p['doc'])), roles: roles),
    );
}

Future<DocumentFormHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
  return app.harness(DocumentFormHarness.kind);
}

void main() {
  const byOperation = {'roleByOperation': _roles, 'settles': true};

  testWidgets('the label of the party follows the operation', (tester) async {
    final rpc = _rpc(party: byOperation);
    final form = await _open(tester, rpc);
    expect(form.field('counterparty').label, 'Постачальник *');

    await form.field('operation').choose('Повернення покупцю');
    await form.settle();
    // The roles the client got are not sent back.
    final sent = asJsonMap(
      asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['header'],
    );
    expect(sent['operation'], 'CUSTOMER_REFUND');
    expect(sent.keys, isNot(contains(r'counterparty$role')));
    expect(sent.keys, isNot(contains(r'counterparty$role$')));
    expect(form.field('counterparty').label, 'Покупець *');
  });

  testWidgets('a declared role: the label of the model', (tester) async {
    final form = await _open(
      tester,
      _rpc(party: {'role': 'BUYER', 'settles': true}),
    );
    expect(form.field('counterparty').label, 'Контрагент *');
  });

  testWidgets('an older server: the label of the model', (tester) async {
    final form = await _open(tester, _rpc(roles: false));
    expect(form.field('counterparty').label, 'Контрагент *');
  });
}
