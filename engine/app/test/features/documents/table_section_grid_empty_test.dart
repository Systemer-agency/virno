// The hint of an empty table part is centred in the visible width of the table.
// In a document whose columns are wider than the window («Нарахування
// зарплати», 1408 px), centring it in the width of the columns would cut off
// its end at the right edge.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

/// The sales invoice with an empty goods table of many wide columns.
FakeRpc _rpc() {
  final meta = deepCopyMap(salesInvoiceMeta);
  final goods = asJsonMap(asJsonList(meta['tables']).first);
  goods['fields'] = [
    ...asJsonList(goods['fields']),
    for (var i = 0; i < 14; i++)
      {'name': 'extra$i', 'label': 'Додаткова колонка $i', 'kind': 'STRING'},
  ];
  final doc = invoiceJson();
  asJsonMap(doc['tables'])['goods'] = <Object?>[];
  return standardRpc()
    ..onValue('meta.documentTypes', [meta, ...documentTypes.skip(1)])
    ..onValue('doc.get', doc);
}

void main() {
  testWidgets('the hint of an empty wide table stays in the visible width', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final goods = app.documentForm.table('goods');
    expect(goods.isEmpty, isTrue);
    final hint = goods.emptyHintRect;
    expect(hint, isNotNull);
    final table = goods.rect;
    expect(hint!.left, greaterThanOrEqualTo(table.left - 0.5));
    expect(hint.right, lessThanOrEqualTo(table.right + 0.5));
  });
}
