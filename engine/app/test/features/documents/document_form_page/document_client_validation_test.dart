import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/livr_meta.dart';
import '../../../support/test_app.dart';

/// An invoice without a counterparty and with a row without an item.
JsonMap _incomplete() {
  final doc = invoiceJson();
  final header = asJsonMap(doc['header'])
    ..remove('counterparty')
    ..remove(r'counterparty$');
  final goods = [
    for (final r in asJsonList(asJsonMap(doc['tables'])['goods']))
      {...asJsonMap(r)}
        ..remove('item')
        ..remove(r'item$'),
  ];
  return {
    ...doc,
    'header': header,
    'tables': {...asJsonMap(doc['tables']), 'goods': goods},
  };
}

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.documentTypes', [
    for (final t in documentTypes) withDocumentLivr(t),
  ])
  ..onValue('doc.get', _incomplete())
  ..on('doc.save', (p) => {...asJsonMap(p['doc']), 'version': 4});

void main() {
  testWidgets('posting checks the required fields on the client, saving does '
      'not', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await form.post();
    expect(rpc.count('doc.save'), 0, reason: 'nothing is sent');
    expect(app.screen, showsText('Перевірте заповнення полів', times: null));
    expect(
      app.screen,
      showsText('Не заповнено поле «Контрагент»', times: null),
    );
    // The cell has its message; the strip lists only what the form has no
    // place for, and the focus is on the first field with an error.
    expect(
      form.table('goods').cellError(0, 'Номенклатура'),
      contains('не заповнено поле «Номенклатура»'),
    );
    expect(
      form.banner,
      hidesText('• Товари, рядок 1: не заповнено поле «Номенклатура»'),
    );
    expect(app.screen.focusedFieldName, 'counterparty');

    // A draft can be saved without them (the formats are fine).
    await form.save();
    expect(rpc.count('doc.save'), 1);
    expect(rpc.lastParams('doc.save')['post'], isFalse);
  });
}
