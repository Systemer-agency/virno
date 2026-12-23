// When the server rejects a draft on «Записати» (Ctrl+S) both by the generic
// check of a value and by a rule of the document type, it answers once with all
// the messages (1001). Each message appears at its own place (the header field
// or the cell of the row), the counter counts them all and the keyboard goes to
// the first one. Nothing is left for the next save.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _typeRule =
    '«Склад магазину» — магазин у цінах продажу. Для магазину в цінах '
    'продажу використовуйте документи модуля «Роздріб»';
const _generic = 'Товари, рядок 1: поле «Ціна»: некоректна ціна';

void main() {
  testWidgets('a draft refused by a rule of the type and by the generic check '
      'of a cell: both messages at their places, the counter counts two', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('doc.get', invoiceJson())
      ..on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])))
      ..onError(
        'doc.save',
        RpcException(
          code: RpcErrorCode.validation,
          message: '$_typeRule; $_generic',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'warehouse', 'message': _typeRule},
              {'field': 'goods[0].price', 'message': _generic},
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await form.save();
    await form.settle();

    expect(rpc.count('doc.save'), 1);
    expect(rpc.lastParams('doc.save')['post'], isFalse);
    expect(form, isShown);
    expect(form.errorNote.counter, '2 помилки');
    expect(form.field('warehouse').errorText, _typeRule);
    expect(form.table('goods').cellError(0, 'Ціна'), _generic);
    // The keyboard on the first place: the header field.
    expect(form.field('warehouse').hasFocus, isTrue);
  });
}
