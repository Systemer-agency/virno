// A damaged stored value is a state of the document, not an error of the call.
// The form opens the document: the banner says what to do, the damaged field
// shows its error, and posting is disabled with the reason.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _message = 'Поле «Покупець»: некоректний ідентифікатор «ЗЛАМАНО»';
const _reason =
    'Збережене значення пошкоджено — виправте поле й запишіть. $_message';

JsonMap _damaged() {
  final doc = invoiceJson(status: 'POSTED');
  (doc['header']! as JsonMap)
    ..['counterparty'] = 'ЗЛАМАНО'
    ..remove(r'counterparty$');
  doc['damaged'] = [
    {'field': 'counterparty', 'message': _message, 'code': 'DAMAGED'},
  ];
  doc['availableActions'] = [
    {'id': 'post', 'enabled': false, 'reason': _reason},
    {'id': 'print', 'enabled': false, 'reason': _reason},
  ];
  return doc;
}

void main() {
  testWidgets(
    'a damaged document opens with the banner and the error of its field',
    (tester) async {
      final rpc = standardRpc()..on('doc.get', (_) => _damaged());
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.harness(DocumentFormHarness.kind);
      expect(form.damagedNote, isShown);
      expect(form.damagedNote.details, contains(_message));
      expect(form.field('counterparty').errorText, _message);
    },
  );
}
