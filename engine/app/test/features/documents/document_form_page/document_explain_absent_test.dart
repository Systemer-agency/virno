// The open-source build has no explanation card: without a module that
// contributes the opener (`explanationOpener`), the form offers none even where
// a server marks a number as explained. There is no «?», and Shift+F1 asks the
// server nothing. With the module, the same form opens the card (the package of
// the explanations and its test `document_explain_test.dart`).
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets('without the module of the explanations a marked field offers '
      'no card: no «?», Shift+F1 asks nothing', (tester) async {
    final doc = invoiceJson(status: 'POSTED');
    doc['fieldStates'] = {
      'counterparty': {'explained': true},
      'goods/*/amount': {'explained': true},
    };
    final rpc = standardRpc()..onValue('doc.get', doc);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final counterparty = app.documentForm.field('counterparty');
    expect(counterparty.isExplained, isFalse);
    await counterparty.explain();
    expect(rpc.count('doc.explanation.get'), 0);
  });
}
