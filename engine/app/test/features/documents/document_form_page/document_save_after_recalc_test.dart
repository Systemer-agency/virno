// Tests an action key pressed before the server responds to the last edit:
// Ctrl+S right after an edit saves the document from the response to that edit,
// not the state before it. The response applies the links of the choice
// (`doc.recalculate {changed}`): because the buyer just changed, the contract
// is cleared; saved immediately, the document would keep the previous buyer's
// contract.
import 'dart:async';
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// A payment: «Покупець» and «Договір» of that buyer.
final _payment = <String, Object?>{
  'code': 'cash.bank_receipt',
  'label': 'Надходження на банківський рахунок',
  'labelPlural': 'Надходження на банківський рахунок',
  'module': 'cash',
  'fields': [
    {'name': 'buyer', 'label': 'Покупець', 'kind': 'STRING'},
    {'name': 'deal', 'label': 'Договір', 'kind': 'STRING'},
  ],
  'tables': <Object?>[],
  'postable': true,
};

JsonMap _doc(JsonMap header) => {
  ...invoiceJson(),
  'type': 'cash.bank_receipt',
  'header': header,
  'tables': <String, Object?>{},
};

/// What the server does with an edit: a contract of another buyer is
/// cleared (the strict condition of the contract).
JsonMap _linked(JsonMap header) => {
  ...header,
  if (header['buyer'] != 'Альфа') 'deal': '',
};

void main() {
  for (final (name, press) in [
    ('Ctrl+S', (DocumentFormHarness f) => f.save()),
    ('Ctrl+Enter', (DocumentFormHarness f) => f.post()),
  ]) {
    testWidgets('the buyer changed and $name at once: the document of the '
        'answer is written, without the contract of the buyer before', (
      tester,
    ) async {
      final gate = Completer<void>();
      JsonMap? saved;
      final rpc = standardRpc()
        ..onValue('ui.prefs.get', const <String, Object?>{})
        ..on('ui.prefs.set', (_) => null)
        ..onValue('meta.documentTypes', [salesInvoiceMeta, _payment])
        ..onValue('doc.get', _doc({'buyer': 'Альфа', 'deal': 'А-1'}))
        ..on('doc.recalculate', (p) async {
          final header = asJsonMap(asJsonMap(p['doc'])['header']);
          await gate.future;
          return _doc(_linked(header));
        })
        ..on('doc.save', (p) {
          saved = asJsonMap(asJsonMap(p['doc'])['header']);
          return {..._doc(saved!), 'version': 4};
        })
        ..on('doc.post', (p) {
          saved = asJsonMap(asJsonMap(p['doc'])['header']);
          return {..._doc(saved!), 'version': 4, 'status': 'POSTED'};
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.document(invoiceId),
      );
      tester.view.physicalSize = const Size(1280, 700);
      await tester.pumpAndSettle();
      final form = app.documentForm;
      // A pending recalculation keeps a busy bar running.
      HarnessSettle.framesOnly();

      await form.field('buyer').focus();
      await app.screen.keys.typeText('Бета');
      await press(form);
      expect(
        saved,
        isNull,
        reason: 'the answer to the edit of the buyer is on its way',
      );
      gate.complete();
      await app.screen.settle();
      await app.screen.settle();
      expect(saved?['buyer'], 'Бета');
      expect(saved?['deal'], '', reason: 'the contract of «Альфа» is gone');
    });
  }
}
