// Tests, in the semantics mode of the web, that what is typed right after a
// choice in a reference field, while the server is still recalculating the
// document for that choice, is kept: «АЦ-1017» stays «АЦ-1017», and a typed
// date stays («жодна набрана цифра не губиться»). The choice moves on only
// after that response (`enterNext`): what is typed meanwhile is held and given
// to the fields that the keyboard comes to.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// The invoice with «Номер постачальника» and «Дата реєстрації» right after
/// «Контрагент».
final _types = [
  for (final t in documentTypes)
    if (t['code'] == 'trade.sales_invoice')
      {
        ...t,
        'fields': [
          for (final f in asJsonList(t['fields'])) ...[
            f,
            if (asJsonMap(f)['name'] == 'counterparty') ...[
              {
                'name': 'supplierNumber',
                'label': 'Номер постачальника',
                'kind': 'STRING',
              },
              {
                'name': 'registrationDate',
                'label': 'Дата реєстрації',
                'kind': 'DATE',
              },
            ],
          ],
        ],
      }
    else
      t,
];

JsonMap _header(FakeRpc rpc, String method) =>
    asJsonMap(asJsonMap(rpc.lastParams(method)['doc'])['header']);

void main() {
  testWidgets('typing right after a choice, while the server recalculates, '
      'keeps every character', (tester) async {
    // The answer to the recalculation of the choice waits until the typing is
    // done.
    Completer<void>? gate;
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', _types)
      ..onValue('doc.get', invoiceJson())
      ..onValue('choice.links.calculate', {
        'changes': <Object?>[],
        'notices': <Object?>[],
      })
      ..on('doc.recalculate', (p) async {
        final doc = recalcInvoice(asJsonMap(p['doc']));
        await gate?.future;
        return doc;
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    final counterparty = form.field('counterparty');
    await counterparty.clear();

    // A pending recalculation keeps a busy bar running.
    HarnessSettle.framesOnly();
    gate = Completer<void>();
    await app.screen.keys.typeText('альф');
    await app.screen.awaitRefSuggest();
    await app.screen.keys.enter();
    expect(counterparty.text, 'ТОВ «Альфа»');
    // The answer to the choice may show or hide the field after it: the
    // keyboard waits for it.
    expect(counterparty.hasFocus, isTrue, reason: 'the answer is on its way');

    // The text is typed before the recalculation of the choice returns, so it
    // is held and then given to the fields that the keyboard comes to.
    await app.screen.keys.typeAsTheBrowserAtOnce('АЦ-1017⏎05112026');
    gate.complete();
    await app.screen.settle();
    // The key door releases what it held a few frames after the response.
    await app.screen.settle();
    final number = form.field('supplierNumber');
    final date = form.field('registrationDate');
    expect(number.text, 'АЦ-1017');
    expect(date.text, '05112026', reason: 'still typed');
    expect(date.hasFocus, isTrue, reason: 'the answer keeps the focus');

    await app.screen.keys.tab();
    expect(date.text, '05.11.2026');
    expect(_header(rpc, 'doc.recalculate')['supplierNumber'], 'АЦ-1017');
    expect(_header(rpc, 'doc.recalculate')['registrationDate'], '2026-11-05');
  });
}
