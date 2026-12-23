// Tests «Отримання в оренду» (`finance.lease_recognition`, mod-finance): «Сума
// визнання» of a finance lease is in the currency of the contract (НП(С)БО 14
// розд. II п. 1), and that of an operating lease is the object value in
// hryvnias. The field has no `currencyOf` on the server, so the form states the
// currency above the header (`LeaseCurrencyNote`).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

const _docId = '0192f000-0000-7000-8000-00000000f201';
const _contractId = '0192f000-0000-7000-8000-00000000f202';
const _usdId = '0192f000-0000-7000-8000-00000000f203';

const _note =
    'Сума визнання — у валюті договору: USD (фінансова оренда, '
    'НП(С)БО 14 розд. II п. 1)';

final _recognitionType = <String, Object?>{
  'code': 'finance.lease_recognition',
  'label': 'Отримання в оренду',
  'labelPlural': 'Отримання в оренду',
  'module': 'finance',
  'fields': [
    {
      'name': 'contract',
      'label': 'Договір оренди',
      'kind': 'REF',
      'refType': 'contract',
      'required': true,
    },
    {'name': 'amount', 'label': 'Сума визнання', 'kind': 'AMOUNT'},
  ],
  'tables': <JsonMap>[],
  'basedOn': <String>[],
  'postable': true,
};

JsonMap _doc() => {
  'id': _docId,
  'type': 'finance.lease_recognition',
  'org': orgId,
  'number': 'ВО-000001',
  'date': '2026-03-01',
  'seq': 1,
  'status': 'DRAFT',
  'deletionMark': false,
  'version': 1,
  'typeLabel': 'Отримання в оренду',
  r'org$': 'ТОВ «Приклад Трейд»',
  'basedOn': null,
  'comment': '',
  'header': {
    'contract': _contractId,
    r'contract$': 'Договір лізингу № Л-1',
    'amount': '10000.00',
  },
  'tables': <String, Object?>{},
  'totals': <String, Object?>{},
};

JsonMap _item(String id, String code, String name, JsonMap data) => {
  'id': id,
  'code': code,
  'name': name,
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'version': 1,
  'data': data,
};

FakeRpc _rpc({required String kind, String? currency}) {
  final contract = _item(_contractId, 'Л-1', 'Договір лізингу № Л-1', {
    'org': orgId,
    'finKind': kind,
    'currency': ?currency,
  });
  final usd = _item(_usdId, 'USD', 'Долар США', <String, Object?>{});
  return standardRpc()
    ..onValue('meta.documentTypes', [...documentTypes, _recognitionType])
    ..onValue('doc.get', _doc())
    ..on('catalog.get', (p) => p['id'] == _usdId ? usd : contract);
}

void main() {
  testWidgets('a finance lease in USD: the amount is in the currency of the '
      'contract', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(kind: 'LEASE_IN_FINANCE', currency: _usdId),
      location: '/documents/$_docId',
    );
    expect(app.screen, showsText(_note));
  });

  testWidgets('an operating lease in USD: hryvnias, no note', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(kind: 'LEASE_IN_OPERATING', currency: _usdId),
      location: '/documents/$_docId',
    );
    expect(app.screen, showsText('Отримання в оренду', times: null));
    expect(app.screen, hidesText(_note));
  });

  testWidgets('a finance lease in hryvnias: no note', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(kind: 'LEASE_IN_FINANCE'),
      location: '/documents/$_docId',
    );
    expect(app.screen, showsText('Отримання в оренду', times: null));
    expect(app.screen, hidesText(_note));
  });
}
